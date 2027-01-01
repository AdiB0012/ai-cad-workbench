//! Where the calls of a program from outside wait (F-310, AD-26).
//!
//! The app's turn loop asks a model for a reply and gets its tool calls. A
//! program from outside does it the other way round: it calls, and wants
//! the answer. The [`Desk`] turns one into the other. [`Driver`] is the
//! turn's model: a request to it answers the program's open call with what
//! is new in it, and the program's next call is the reply. So the turn runs
//! as with any model, with the same gate, plan card, Verify and limits.
//!
//! One program works at a time, and makes one call at a time. A call that
//! needs the user waits here, but no longer than a client waits: then it is
//! let go with a word on what the app waits for, and
//! [`driven::WAIT_FOR_USER`] fetches the answer.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use acw_agent::Waiting;
use acw_agent::driven::{self, Told};
use acw_gateway::{
    Abilities, Chat, ChatRequest, Detect, GatewayError, Part, Piece, Provider, Reply, Sink, Stop,
    ToolCall, Usage,
};
use acw_mcp::{Answer, Call, Client};
use tokio::sync::oneshot;

/// How long a call waits for its answer before it is let go. Clients give up
/// on a call after a minute or more.
const HOLD: Duration = Duration::from_secs(45);

/// The same for Claude Code on a line, which waits far longer: a shorter
/// wait only costs its user tokens. It stays below the five minutes its
/// model's prompt cache lives.
const HOLD_CLAUDE_CODE: Duration = Duration::from_secs(4 * 60);

/// How long the calls of `client` wait.
pub fn hold(client: &Client) -> Duration {
    if client.line && client.name == "claude-code" {
        HOLD_CLAUDE_CODE
    } else {
        HOLD
    }
}

/// What a turn of a program can do: it sees pictures, and its context
/// window is its own matter.
pub const ABILITIES: Abilities = Abilities {
    tools: true,
    images: true,
    structured_output: false,
    streaming: false,
    thinking: false,
    context_tokens: None,
    output_tokens: None,
};

/// What the desk made of a call.
#[derive(Debug)]
pub enum Taken {
    /// It begins a piece of work: the app starts the turn, then calls
    /// [`Desk::begin`], or answers why it does not.
    Begins(Call),
    /// It begins one while another program works, and that one may have gone:
    /// its last call is still open, and a line that ended with an open call
    /// counts as gone only after some seconds.
    Later(Call),
    /// It waits, under this number, until the turn answers it or
    /// [`Desk::let_go`] does.
    Waits(u64),
    /// It has its answer.
    Answered,
}

/// The desk, shared by the server's calls, the turn and the workbench. Its
/// lock is held only to look and to note, never while anybody waits.
#[derive(Debug, Default)]
pub struct Desk(Mutex<Book>);

#[derive(Debug, Default)]
struct Book {
    work: Option<Work>,
    /// Numbers the works and the calls.
    last: u64,
}

/// A piece of work, from the program's `start_work` to the last word on it.
#[derive(Debug)]
struct Work {
    number: u64,
    /// The program, by the server's number for it.
    client: u64,
    stage: Stage,
    /// The call that waits for its answer, by its number.
    open: Option<(u64, Call)>,
    /// The answer to a call that was let go before.
    ready: Option<Answer>,
}

#[derive(Debug)]
enum Stage {
    /// The turn waits for the program's next call.
    Listens(oneshot::Sender<Made>),
    /// The app works on the last call.
    Works,
    /// The app waits for the user; what the program reads until then.
    Waits(Waiting, Answer),
    /// The work is over.
    Over,
}

/// What a program did next: the turn's next reply.
#[derive(Debug)]
enum Made {
    Call(ToolCall),
    Finished(String),
}

const START_FIRST: &str = "No piece of work is open in the app. Call start_work first, with what \
the user asked for.";
pub const ANOTHER_WORKS: &str = "Another program works in the app right now. Try again later.";
const STILL_OPEN: &str = "Your last piece of work is still open in the app. Go on with it, or end \
it with finish_work.";
const ONE_AT_A_TIME: &str = "This call did not run: your last one is still open. Make one call at a \
time, and make this one again if you still need it.";
const NOTHING_OPEN: &str = "Nothing waits: every call of yours has its answer. Go on with your \
work, or end it with finish_work.";

impl Work {
    fn is_over(&self) -> bool {
        matches!(self.stage, Stage::Over)
    }

    /// What a call reads while the work goes on without it.
    fn meanwhile(&self) -> Answer {
        match &self.stage {
            Stage::Waits(_, answer) => answer.clone(),
            _ => Answer::text(driven::still_waits(None), false),
        }
    }

    /// Answers the open call, or keeps the answer for the next one when
    /// nobody waits for it.
    fn answer(&mut self, answer: Answer) {
        let unread = match self.open.take() {
            Some((_, call)) => call.answer(answer).err(),
            None => Some(answer),
        };
        if unread.is_some() {
            self.ready = unread;
        }
    }
}

impl Desk {
    fn book(&self) -> MutexGuard<'_, Book> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes `call` of the program `client`.
    pub fn take(&self, client: u64, call: Call) -> Taken {
        let mut book = self.book();
        let Book { work, last } = &mut *book;
        let refuse = |call: Call, why: &str| {
            let _ = call.answer(Answer::text(why, true));
            Taken::Answered
        };
        let begins = call.name == driven::START_WORK;
        let Some(work) = work else {
            return if begins {
                Taken::Begins(call)
            } else {
                refuse(call, START_FIRST)
            };
        };
        if work.client != client {
            return match (work.is_over(), begins) {
                (true, true) => Taken::Begins(call),
                (true, false) => refuse(call, START_FIRST),
                (false, true) if work.open.is_some() => Taken::Later(call),
                (false, _) => refuse(call, ANOTHER_WORKS),
            };
        }
        if begins {
            return match &work.stage {
                // A new task sets a question or a plan aside, as a message
                // of the user does.
                Stage::Over
                | Stage::Waits(Waiting::Answers | Waiting::Approval | Waiting::ProjectPlan, _) => {
                    Taken::Begins(call)
                }
                Stage::Waits(waiting, _) => refuse(call, &driven::still_waits(Some(*waiting))),
                Stage::Listens(_) | Stage::Works => refuse(call, STILL_OPEN),
            };
        }
        let waits = call.name == driven::WAIT_FOR_USER;
        if let Some(mut answer) = work.ready.take() {
            if !waits {
                let note =
                    "This call did not run. The answer to the one before it is here only now:";
                answer.content.insert(0, acw_mcp::Piece::Text(note.into()));
                answer.is_error = true;
            }
            // Nobody waits for this one either: the next call gets it.
            work.ready = call.answer(answer).err();
            return Taken::Answered;
        }
        if work.is_over() {
            return refuse(call, START_FIRST);
        }
        if work.open.as_ref().is_some_and(|(_, open)| !open.is_over()) {
            return refuse(call, ONE_AT_A_TIME);
        }
        if waits {
            if matches!(work.stage, Stage::Listens(_)) {
                let _ = call.answer(Answer::text(NOTHING_OPEN, false));
                return Taken::Answered;
            }
        } else {
            let finishes = call.name == driven::FINISH_WORK;
            let message = call.input["message"].as_str().map(str::trim);
            if finishes {
                let length = message.map_or(0, |m| m.chars().count());
                if !(1..=driven::MAX_SAID).contains(&length) {
                    let why = format!(
                        "finish_work takes a `message` of 1 to {} characters; this one has {length}.",
                        driven::MAX_SAID
                    );
                    return refuse(call, &why);
                }
            }
            let Stage::Listens(_) = work.stage else {
                let mut answer = work.meanwhile();
                let note = "This call did not run.";
                answer.content.insert(0, acw_mcp::Piece::Text(note.into()));
                answer.is_error = true;
                let _ = call.answer(answer);
                return Taken::Answered;
            };
            let made = match message {
                Some(message) if finishes => Made::Finished(message.to_string()),
                _ => Made::Call(ToolCall {
                    id: format!("mcp-{}", *last + 1),
                    name: call.name.clone(),
                    input: call.input.clone(),
                }),
            };
            if let Stage::Listens(turn) = std::mem::replace(&mut work.stage, Stage::Works) {
                // A turn that was stopped just now listens no more; the
                // call then gets the last word on it.
                let _ = turn.send(made);
            }
        }
        *last += 1;
        work.open = Some((*last, call));
        Taken::Waits(*last)
    }

    /// The turn of the work that `call` of `client` began has started.
    /// Answers the work's number, for its [`Driver`].
    fn begin(&self, client: u64, call: Call) -> u64 {
        let mut book = self.book();
        book.last += 1;
        let number = book.last;
        book.work = Some(Work {
            number,
            client,
            stage: Stage::Works,
            open: Some((number, call)),
            ready: None,
        });
        number
    }

    /// The turn of the work `number` did not start after all: its call comes
    /// back, for whoever says why.
    pub fn takes_back(&self, number: u64) -> Option<Call> {
        let mut book = self.book();
        let work = book.work.take_if(|work| work.number == number)?;
        work.open.map(|(_, call)| call)
    }

    /// Lets the call `number` go, if it still waits: its program reads what
    /// the app is at.
    pub fn let_go(&self, number: u64) {
        if let Some(work) = &mut self.book().work
            && let Some((_, call)) = work.open.take_if(|(open, _)| *open == number)
        {
            let _ = call.answer(work.meanwhile());
        }
    }

    /// Whether the program `client` still waits for the user's word on its
    /// questions, its plan or its call: then the turn that follows is its.
    pub fn waits_for_user(&self, client: u64) -> bool {
        self.book()
            .work
            .as_ref()
            .is_some_and(|work| work.client == client && matches!(work.stage, Stage::Waits(..)))
    }

    /// The user has answered: the turn goes on.
    pub fn goes_on(&self) {
        if let Some(work) = &mut self.book().work
            && matches!(work.stage, Stage::Waits(..))
        {
            work.stage = Stage::Works;
        }
    }

    /// The work's turn waits for the user, for `waiting`. Until they
    /// decided, the program reads what `said` gives.
    pub fn waits(&self, waiting: Waiting, said: impl FnOnce() -> Vec<Part>) {
        if let Some(work) = &mut self.book().work
            && !work.is_over()
            && !matches!(&work.stage, Stage::Waits(before, _) if *before == waiting)
        {
            let mut parts = said();
            parts.push(Part::Text(driven::still_waits(Some(waiting))));
            let mut answer = answer_of(parts);
            answer.is_error = false;
            work.stage = Stage::Waits(waiting, answer);
        }
    }

    /// The work is over; `said` is the last word on it.
    pub fn over(&self, said: impl FnOnce() -> Vec<Part>) {
        if let Some(work) = &mut self.book().work
            && !work.is_over()
        {
            work.stage = Stage::Over;
            work.answer(answer_of(said()));
        }
    }

    /// The program with this number has gone, or every program with `None`:
    /// its work ends at its turn's next request.
    pub fn left(&self, client: Option<u64>) {
        let mut book = self.book();
        if book
            .work
            .as_ref()
            .is_some_and(|work| client.is_none_or(|client| work.client == client))
        {
            book.work = None;
        }
    }

    /// The program that works in the app now, by the server's number for it.
    pub fn working(&self) -> Option<u64> {
        let book = self.book();
        book.work
            .as_ref()
            .filter(|work| !work.is_over())
            .map(|work| work.client)
    }

    /// Answers the open call of the work `number` with `parts`, and
    /// listens for the next one. `None` when the program has gone.
    fn listen(&self, number: u64, parts: Vec<Part>) -> Option<oneshot::Receiver<Made>> {
        let mut book = self.book();
        let work = book
            .work
            .as_mut()
            .filter(|work| work.number == number && !work.is_over())?;
        let (turn, made) = oneshot::channel();
        work.stage = Stage::Listens(turn);
        work.answer(answer_of(parts));
        Some(made)
    }
}

/// What a program gets of a request's `parts`.
fn answer_of(parts: Vec<Part>) -> Answer {
    let mut is_error = false;
    let content = parts
        .into_iter()
        .filter_map(|part| match part {
            Part::Text(text) => Some(acw_mcp::Piece::Text(text)),
            Part::ToolResult(result) => {
                is_error |= result.is_error;
                Some(acw_mcp::Piece::Text(result.content))
            }
            Part::Image(image) => Some(acw_mcp::Piece::Image {
                media_type: image.media_type.mime(),
                bytes: image.bytes,
            }),
            Part::ToolCall(_) | Part::Opaque(_) => None,
        })
        .collect();
    Answer { content, is_error }
}

/// A program from outside where the turn's model stands, for one piece of
/// its work.
pub struct Driver {
    desk: Arc<Desk>,
    work: u64,
    /// The program's name, as the app shows it.
    name: String,
    told: Mutex<Told>,
}

impl Driver {
    /// The program `client`, which the app shows as `name`, begins a piece
    /// of work with `call`.
    pub fn begins(desk: Arc<Desk>, client: u64, name: &str, call: Call) -> Self {
        Self {
            work: desk.begin(client, call),
            desk,
            name: name.to_string(),
            told: Mutex::default(),
        }
    }

    /// The number of its work, and of the call that began it.
    pub fn work(&self) -> u64 {
        self.work
    }

    async fn reply(
        &self,
        request: &ChatRequest,
        sink: &mut Sink<'_>,
    ) -> Result<Reply, GatewayError> {
        let new = {
            let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
            told.next(request)
        };
        let left = || GatewayError::Left(self.name.clone());
        let made = self.desk.listen(self.work, new).ok_or_else(left)?;
        let (stop, part) = match made.await.map_err(|_| left())? {
            Made::Call(call) => (Stop::ToolUse, Part::ToolCall(call)),
            Made::Finished(message) => {
                sink(Piece::Text(&message));
                (Stop::End, Part::Text(message))
            }
        };
        Ok(Reply {
            stop,
            // The program's tokens are its own user's.
            usage: Usage::default(),
            content: vec![part],
            thought: false,
        })
    }
}

impl Provider for Driver {
    fn model(&self) -> &str {
        &self.name
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        Box::pin(self.reply(request, sink))
    }

    fn capabilities(&self) -> Detect<'_> {
        Box::pin(async { Err(GatewayError::Setup("a program is asked for nothing".into())) })
    }

    /// Nothing is lost on the way that asking again would bring back.
    fn tries_again(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use acw_gateway::Message;
    use serde_json::{Value, json};

    use super::*;

    /// The two sides of a call.
    type Asked = (Call, oneshot::Receiver<Answer>);

    fn call(name: &str) -> Asked {
        Call::new(
            None,
            name.into(),
            json!({ "message": "Done.", "task": "t" }),
        )
    }

    /// What a call was answered, if it was.
    fn told(answer: &mut oneshot::Receiver<Answer>) -> Option<(String, bool)> {
        let answer = answer.try_recv().ok()?;
        let texts: Vec<&str> = answer
            .content
            .iter()
            .map(|piece| match piece {
                acw_mcp::Piece::Text(text) => text.as_str(),
                acw_mcp::Piece::Image { .. } => "<image>",
            })
            .collect();
        Some((texts.join("\n"), answer.is_error))
    }

    fn text(said: &str) -> Vec<Part> {
        vec![Part::Text(said.into())]
    }

    /// The desk with a piece of work of the program 1, whose first call was
    /// answered: its turn listens.
    fn listening() -> (Desk, u64, oneshot::Receiver<Made>) {
        let desk = Desk::default();
        let (begins, mut begun) = call(driven::START_WORK);
        let Taken::Begins(begins) = desk.take(1, begins) else {
            panic!("the work begins")
        };
        let work = desk.begin(1, begins);
        let made = desk.listen(work, text("the instructions")).unwrap();
        assert_eq!(told(&mut begun), Some(("the instructions".into(), false)));
        (desk, work, made)
    }

    /// Takes `asked` at the desk of the program 1; the number it waits under.
    fn waits(desk: &Desk, asked: Call) -> u64 {
        match desk.take(1, asked) {
            Taken::Waits(number) => number,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_call_becomes_the_turns_reply_and_the_next_request_its_answer() {
        let (desk, work, mut made) = listening();
        let (asked, mut answer) = call("add_hole");
        waits(&desk, asked);
        let Ok(Made::Call(reply)) = made.try_recv() else {
            panic!("the turn has its reply")
        };
        assert_eq!(reply.name, "add_hole");
        assert_eq!(told(&mut answer), None, "the app works on it");
        // A second call while the first is open does not run.
        let (second, mut refused) = call("add_shell");
        assert!(matches!(desk.take(1, second), Taken::Answered));
        assert!(told(&mut refused).is_some_and(|(said, error)| error && said == ONE_AT_A_TIME));
        let mut made = desk.listen(work, text("a hole")).unwrap();
        assert_eq!(told(&mut answer), Some(("a hole".into(), false)));
        let (ends, _open) = call(driven::FINISH_WORK);
        waits(&desk, ends);
        assert!(matches!(made.try_recv(), Ok(Made::Finished(said)) if said == "Done."));
    }

    #[test]
    fn a_call_that_was_let_go_is_answered_once_the_program_asks_again() {
        let (desk, work, _made) = listening();
        let (asked, mut answer) = call("submit_plan");
        let number = waits(&desk, asked);
        desk.let_go(number + 7);
        assert_eq!(told(&mut answer), None, "another call's time is up");
        desk.let_go(number);
        let still = driven::still_waits(None);
        assert_eq!(told(&mut answer), Some((still, false)));

        // The user has the plan on the screen: the program hears that.
        desk.waits(Waiting::Approval, Vec::new);
        assert!(desk.waits_for_user(1) && !desk.waits_for_user(2));
        let (other, mut refused) = call("add_hole");
        assert!(matches!(desk.take(1, other), Taken::Answered));
        let (said, error) = told(&mut refused).unwrap();
        assert!(error && said.starts_with("This call did not run"), "{said}");
        assert!(said.contains("approve"), "{said}");
        let (again, mut answer) = call(driven::WAIT_FOR_USER);
        let number = waits(&desk, again);
        desk.let_go(number);
        assert!(told(&mut answer).unwrap().0.contains("approve"));

        // They approve while nobody asks: the answer stays for the next call.
        desk.goes_on();
        assert!(!desk.waits_for_user(1));
        let _made = desk.listen(work, text("approved")).unwrap();
        let (again, mut answer) = call(driven::WAIT_FOR_USER);
        assert!(matches!(desk.take(1, again), Taken::Answered));
        assert_eq!(told(&mut answer), Some(("approved".into(), false)));
        // And now nothing waits.
        let (again, mut answer) = call(driven::WAIT_FOR_USER);
        assert!(matches!(desk.take(1, again), Taken::Answered));
        assert_eq!(told(&mut answer), Some((NOTHING_OPEN.into(), false)));
    }

    /// The user presses Escape in Claude Code while a call is open: its
    /// answer comes with the next call, which does not run.
    #[test]
    fn a_call_the_program_gave_up_leaves_its_answer_for_the_next() {
        let (desk, work, _made) = listening();
        let (asked, given_up) = call("add_hole");
        waits(&desk, asked);
        drop(given_up);
        let _made = desk.listen(work, text("a hole")).unwrap();
        let (next, mut answer) = call("add_shell");
        assert!(matches!(desk.take(1, next), Taken::Answered));
        let (said, error) = told(&mut answer).unwrap();
        assert!(
            error && said.contains("did not run") && said.ends_with("a hole"),
            "{said}"
        );
    }

    #[test]
    fn a_new_task_sets_a_plan_aside_but_no_change_that_waits() {
        let (desk, _, _made) = listening();
        let (open, _answer) = call("submit_plan");
        waits(&desk, open);
        desk.waits(Waiting::Review, || text("5 of 5 hold."));
        let (anew, mut refused) = call(driven::START_WORK);
        assert!(matches!(desk.take(1, anew), Taken::Answered));
        let (said, error) = told(&mut refused).unwrap();
        assert!(error && said.contains("accept or reject"), "{said}");
        desk.waits(Waiting::Approval, Vec::new);
        let (anew, _open) = call(driven::START_WORK);
        assert!(matches!(desk.take(1, anew), Taken::Begins(_)));
    }

    #[test]
    fn work_waits_for_a_program_that_may_have_gone_with_its_call_open() {
        let (desk, _, _made) = listening();
        let (open, _waits) = call("add_hole");
        assert!(matches!(desk.take(1, open), Taken::Waits(_)));
        let (theirs, _later) = call(driven::START_WORK);
        assert!(matches!(desk.take(2, theirs), Taken::Later(_)));
        let (theirs, mut refused) = call("add_hole");
        assert!(matches!(desk.take(2, theirs), Taken::Answered));
        assert_eq!(told(&mut refused), Some((ANOTHER_WORKS.into(), true)));
        desk.left(Some(1));
        let (theirs, _begins) = call(driven::START_WORK);
        assert!(matches!(desk.take(2, theirs), Taken::Begins(_)));
    }

    #[test]
    fn the_last_word_ends_the_work_and_frees_the_desk() {
        let (desk, work, mut made) = listening();
        assert_eq!(desk.working(), Some(1));
        let (theirs, mut refused) = call(driven::START_WORK);
        assert!(matches!(desk.take(2, theirs), Taken::Answered));
        assert_eq!(told(&mut refused), Some((ANOTHER_WORKS.into(), true)));
        desk.over(|| text("stopped"));
        desk.over(|| panic!("it is over already"));
        assert!(made.try_recv().is_err(), "the turn hears of no call");
        assert_eq!(desk.working(), None);
        assert!(desk.listen(work, Vec::new()).is_none());
        let (late, mut answer) = call("add_hole");
        assert!(matches!(desk.take(1, late), Taken::Answered));
        assert!(told(&mut answer).unwrap().0.ends_with("stopped"));
        let (late, mut answer) = call("add_hole");
        assert!(matches!(desk.take(1, late), Taken::Answered));
        assert_eq!(told(&mut answer), Some((START_FIRST.into(), true)));
        let (theirs, _open) = call(driven::START_WORK);
        assert!(matches!(desk.take(2, theirs), Taken::Begins(_)));
    }

    #[test]
    fn a_message_to_the_user_has_a_length() {
        let (desk, _, _made) = listening();
        for message in [String::new(), "a".repeat(driven::MAX_SAID + 1)] {
            let input: Value = json!({ "message": message });
            let (ends, mut refused) = Call::new(None, driven::FINISH_WORK.into(), input);
            assert!(matches!(desk.take(1, ends), Taken::Answered));
            assert!(told(&mut refused).unwrap().1);
        }
    }

    /// The turn of a program that left ends as a failed reply that names it.
    #[test]
    fn a_program_that_left_gives_no_reply() {
        let desk = Arc::new(Desk::default());
        let (begins, _open) = call(driven::START_WORK);
        let driver = Driver::begins(Arc::clone(&desk), 1, "Claude Code", begins);
        assert_eq!(driver.model(), "Claude Code");
        let request = ChatRequest {
            system: "the instructions".into(),
            messages: vec![Message {
                role: acw_gateway::Role::User,
                parts: text("a mount"),
            }],
            max_tokens: 1,
            tools: Vec::new(),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut nothing = |_: Piece<'_>| {};
        let left = runtime.block_on(async {
            let mut reply = driver.chat(&request, &mut nothing);
            tokio::select! {
                biased;
                _ = &mut reply => panic!("nobody called"),
                () = tokio::task::yield_now() => {}
            }
            desk.left(Some(2));
            assert_eq!(desk.working(), Some(1));
            desk.left(Some(1));
            reply.await
        });
        assert_eq!(left, Err(GatewayError::Left("Claude Code".into())));
        let mut nothing = |_: Piece<'_>| {};
        let again = runtime.block_on(driver.chat(&request, &mut nothing));
        assert_eq!(again, Err(GatewayError::Left("Claude Code".into())));
    }

    #[test]
    fn claude_code_on_a_line_waits_longer() {
        let client = |name: &str, line| Client {
            id: 1,
            name: name.into(),
            version: "1".into(),
            line,
        };
        assert_eq!(hold(&client("claude-code", true)), HOLD_CLAUDE_CODE);
        assert_eq!(hold(&client("claude-code", false)), HOLD);
        assert_eq!(hold(&client("other", true)), HOLD);
    }
}
