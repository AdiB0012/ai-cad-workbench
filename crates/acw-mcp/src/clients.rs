//! The programs the user connects from outside (F-310): who they are, and
//! until when each counts as connected.
//!
//! A program on a line is connected as long as the line is. Over HTTP each
//! request may stand alone (MCP 2026-07-28), so no connection says that a
//! program has gone: there it counts as connected until it asked nothing
//! for [`SILENT`]. The time the app waits with it, for the user's word on
//! its work, does not count. The programs of one name and version that come
//! over HTTP count as one, since nothing tells them apart.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rmcp::model::Implementation;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::Call;

/// How long a program over HTTP may ask nothing and still count as
/// connected.
pub const SILENT: Duration = Duration::from_secs(5 * 60);

/// How often the server looks for programs that went silent.
pub(crate) const LOOK_EVERY: Duration = Duration::from_secs(15);

/// A program that is connected, as it names itself. Its name and version
/// are text from outside: data, and nothing to go by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    /// The server's own number for it.
    pub id: u64,
    pub name: String,
    pub version: String,
    /// It is on a line, not on HTTP.
    pub line: bool,
}

/// What a program from outside did.
#[derive(Debug)]
pub enum Event {
    /// It connected, or asked something again after it was silent.
    Came(Client),
    /// It called one of the offered tools.
    Called { client: Client, call: Call },
    /// The program with this id has gone.
    Left(u64),
}

/// Whether the app still waits for the user with the program of this
/// number.
pub(crate) type Awaits = Box<dyn Fn(u64) -> bool + Send + Sync>;

pub(crate) struct Clients {
    events: mpsc::UnboundedSender<Event>,
    awaits: Awaits,
    book: Mutex<Book>,
}

#[derive(Default)]
struct Book {
    last_id: u64,
    known: BTreeMap<u64, Known>,
}

struct Known {
    client: Client,
    heard: Instant,
    /// Its calls the app has not answered.
    open: usize,
}

impl Clients {
    pub(crate) fn new(events: mpsc::UnboundedSender<Event>, awaits: Awaits) -> Self {
        Self {
            events,
            awaits,
            book: Mutex::default(),
        }
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A line opened: its program counts as connected until the answer is
    /// dropped, and shows from its first request on.
    pub(crate) fn line(self: &Arc<Self>) -> Line {
        let mut book = self.book();
        book.last_id += 1;
        Line {
            clients: Arc::clone(self),
            id: book.last_id,
        }
    }

    /// The program on `line`, or the one over HTTP that calls itself
    /// `info`, asked something. Its book stays locked until what it did is
    /// told, so the events of one program keep their order.
    fn heard<'a>(
        &self,
        book: &'a mut Book,
        line: Option<u64>,
        info: Option<Implementation>,
    ) -> &'a mut Known {
        let (name, version) = info.map_or_else(Default::default, |i| (i.name, i.version));
        let known = line.or_else(|| {
            let same = |known: &&Known| {
                let client = &known.client;
                !client.line && client.name == name && client.version == version
            };
            book.known.values().find(same).map(|known| known.client.id)
        });
        let id = known.unwrap_or_else(|| {
            book.last_id += 1;
            book.last_id
        });
        let known = book.known.entry(id).or_insert_with(|| {
            let client = Client {
                id,
                name,
                version,
                line: line.is_some(),
            };
            let _ = self.events.send(Event::Came(client.clone()));
            Known {
                client,
                heard: Instant::now(),
                open: 0,
            }
        });
        known.heard = Instant::now();
        known
    }

    pub(crate) fn hear(&self, line: Option<u64>, info: Option<Implementation>) {
        self.heard(&mut self.book(), line, info);
    }

    /// Hands `call` on with who made it. The program is not silent until
    /// the answer is dropped. `None` when nobody takes calls any more.
    pub(crate) fn call(
        self: &Arc<Self>,
        line: Option<u64>,
        info: Option<Implementation>,
        call: Call,
    ) -> Option<Open> {
        let mut book = self.book();
        let known = self.heard(&mut book, line, info);
        known.open += 1;
        let client = known.client.clone();
        let open = Open {
            clients: Arc::clone(self),
            id: client.id,
        };
        let sent = self.events.send(Event::Called { client, call });
        // `open` locks the book as it is dropped.
        drop(book);
        sent.is_ok().then_some(open)
    }

    /// Programs over HTTP that were silent for [`SILENT`] have gone. One the
    /// app waits with has nothing to ask: its user may read its plan for an
    /// hour, and it gets the whole time again once they decided.
    pub(crate) fn let_go_of_silent(&self) {
        self.book().known.retain(|id, known| {
            if (self.awaits)(*id) {
                known.heard = Instant::now();
            }
            let stays = known.client.line || known.open > 0 || known.heard.elapsed() < SILENT;
            if !stays {
                let _ = self.events.send(Event::Left(*id));
            }
            stays
        });
    }
}

/// A line that is open.
pub(crate) struct Line {
    clients: Arc<Clients>,
    id: u64,
}

impl Line {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        // One that asked nothing never showed.
        if self.clients.book().known.remove(&self.id).is_some() {
            let _ = self.clients.events.send(Event::Left(self.id));
        }
    }
}

/// A call the app has not answered.
pub(crate) struct Open {
    clients: Arc<Clients>,
    id: u64,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(known) = self.clients.book().known.get_mut(&self.id) {
            known.open = known.open.saturating_sub(1);
            known.heard = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    fn program(name: &str) -> Option<Implementation> {
        Some(Implementation::new(name, "1.0"))
    }

    fn told(events: &mut mpsc::UnboundedReceiver<Event>) -> Vec<String> {
        std::iter::from_fn(|| events.try_recv().ok())
            .map(|event| match event {
                Event::Came(client) => format!("{} came", client.name),
                Event::Called { client, call } => format!("{} called {}", client.name, call.name),
                Event::Left(id) => format!("{id} left"),
            })
            .collect()
    }

    fn call(name: &str) -> Call {
        Call {
            id: None,
            name: name.into(),
            input: serde_json::json!({}),
            answer: tokio::sync::oneshot::channel().0,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_over_http_has_gone_once_it_was_silent() {
        let (sender, mut events) = mpsc::unbounded_channel();
        let clients = Arc::new(Clients::new(sender, Box::new(|_| false)));
        clients.hear(None, program("a"));
        clients.hear(None, program("a"));
        clients.hear(None, program("b"));
        assert_eq!(told(&mut events), ["a came", "b came"]);
        // A call under way is no silence, however long it takes.
        let open = clients.call(None, program("a"), call("measure"));
        assert_eq!(told(&mut events), ["a called measure"]);
        tokio::time::advance(SILENT).await;
        clients.let_go_of_silent();
        assert_eq!(told(&mut events), ["2 left"]);
        drop(open);
        tokio::time::advance(SILENT - Duration::from_secs(1)).await;
        clients.let_go_of_silent();
        assert!(told(&mut events).is_empty());
        tokio::time::advance(Duration::from_secs(1)).await;
        clients.let_go_of_silent();
        assert_eq!(told(&mut events), ["1 left"]);
        // It may come back.
        clients.hear(None, program("a"));
        assert_eq!(told(&mut events), ["a came"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_the_app_waits_with_has_not_gone() {
        let (sender, mut events) = mpsc::unbounded_channel();
        let reads = Arc::new(AtomicBool::new(true));
        let user = Arc::clone(&reads);
        let awaits = move |id| id == 1 && user.load(Ordering::SeqCst);
        let clients = Arc::new(Clients::new(sender, Box::new(awaits)));
        clients.hear(None, program("a"));
        clients.hear(None, program("b"));
        assert_eq!(told(&mut events), ["a came", "b came"]);
        // The user reads the plan of "a" for an hour.
        for _ in 0..240 {
            tokio::time::advance(LOOK_EVERY).await;
            clients.let_go_of_silent();
        }
        assert_eq!(told(&mut events), ["2 left"]);
        // They approved it, and "a" has its time to come for the answer.
        reads.store(false, Ordering::SeqCst);
        tokio::time::advance(SILENT - Duration::from_secs(1)).await;
        clients.let_go_of_silent();
        assert!(told(&mut events).is_empty());
        tokio::time::advance(Duration::from_secs(1)).await;
        clients.let_go_of_silent();
        assert_eq!(told(&mut events), ["1 left"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_on_a_line_stays_until_the_line_ends() {
        let (sender, mut events) = mpsc::unbounded_channel();
        let clients = Arc::new(Clients::new(sender, Box::new(|_| false)));
        // Two programs of one name have a line each.
        let (one, two, silent) = (clients.line(), clients.line(), clients.line());
        clients.hear(Some(one.id()), program("a"));
        clients.hear(Some(two.id()), program("a"));
        assert_eq!(told(&mut events), ["a came", "a came"]);
        tokio::time::advance(SILENT * 10).await;
        clients.let_go_of_silent();
        assert!(told(&mut events).is_empty());
        drop(two);
        assert_eq!(told(&mut events), ["2 left"]);
        drop(silent);
        assert!(told(&mut events).is_empty(), "nobody had seen it");
        drop(one);
        assert_eq!(told(&mut events), ["1 left"]);
    }
}
