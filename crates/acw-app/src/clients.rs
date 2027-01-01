//! Programs from outside that work in the app, such as the Claude Code the
//! user started (F-310, NF-15, AD-26): the switch, the MCP server while it
//! is on, and who is connected.
//!
//! The server runs only while the user's switch is on and local-only mode
//! is off: what a program reads here goes to its own model, wherever that
//! runs. Its token lives as long as it does. So that one command line keeps
//! working, the app files the port and the token in the OS keychain, where
//! its own `--mcp` start ([`crate::bridge`]) finds them. The state the
//! window gets never holds the token.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use acw_agent::driven;
use acw_mcp::{Answer, Client, Event, Server};
use serde::Serialize;
use tauri::{AppHandle, Runtime};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::commands::{Bench, blocking};
use crate::desk::{self, Desk, Taken};
use crate::workbench::Failure;

/// The name the server has in a program's settings.
const SERVER_NAME: &str = "ai-cad-workbench";

/// The clients slice: the switch, the server and who is connected.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ClientsView {
    /// The user's switch.
    pub on: bool,
    pub state: ServerState,
    /// Why the server does not run, when its state is `failed`.
    pub error: Option<String>,
    /// The address for programs that connect over HTTP.
    pub address: Option<String>,
    /// Why the way in is not in the OS keychain: without it only a program
    /// that is given the address and the token connects.
    pub unkept: Option<String>,
    /// The programs that are connected, the first to come first.
    pub connected: Vec<ClientView>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
    /// The switch is off.
    #[default]
    Off,
    /// The switch is on, and the server starts.
    Starting,
    On,
    /// The switch is on, but local-only mode is too.
    LocalOnly,
    Failed,
}

/// A connected program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClientView {
    pub id: u64,
    /// Its name as it gave it, made plain ([`driven::shown_name`]).
    pub name: String,
    /// Whether it has a piece of work open in the app.
    pub works: bool,
}

/// What the user copies to connect a program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lines {
    /// The command that tells Claude Code of the app.
    pub claude_code: String,
    /// What Claude Desktop's settings file takes.
    pub claude_desktop: String,
}

/// The address and the token, for a program that connects over HTTP.
#[derive(Clone, Serialize)]
pub struct Way {
    pub address: String,
    pub token: String,
}

/// The server and who is connected, shared by the workbench, which shows
/// them, and by the server's own task.
#[derive(Default)]
pub struct Clients {
    pub desk: Arc<Desk>,
    book: Mutex<Book>,
    /// Held while the server starts or ends: one goes after the other.
    changing: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Book {
    running: Option<Running>,
    error: Option<String>,
    unkept: Option<String>,
    connected: BTreeMap<u64, Client>,
}

struct Running {
    server: Server,
    /// Takes the programs' calls.
    task: tauri::async_runtime::JoinHandle<()>,
}

impl Clients {
    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The slice, with the user's switch and local-only mode.
    pub fn view(&self, on: bool, local_only: bool) -> ClientsView {
        let book = self.book();
        let state = match (&book.running, on) {
            (_, false) => ServerState::Off,
            (_, true) if local_only => ServerState::LocalOnly,
            (Some(_), _) => ServerState::On,
            (None, _) if book.error.is_some() => ServerState::Failed,
            // A window that has just opened shows it before the start.
            (None, _) => ServerState::Starting,
        };
        let runs = state == ServerState::On;
        let working = self.desk.working();
        ClientsView {
            on,
            state,
            error: book.error.clone().filter(|_| state == ServerState::Failed),
            address: book
                .running
                .as_ref()
                .filter(|_| runs)
                .map(|running| running.server.url()),
            unkept: book.unkept.clone().filter(|_| runs),
            connected: book
                .connected
                .values()
                .filter(|_| runs)
                .map(|client| ClientView {
                    id: client.id,
                    name: driven::shown_name(&client.name),
                    works: working == Some(client.id),
                })
                .collect(),
        }
    }

    /// The address and the token of the server that runs.
    pub fn way(&self) -> Option<Way> {
        let book = self.book();
        let server = &book.running.as_ref()?.server;
        Some(Way {
            address: server.url(),
            token: server.token().secret().to_string(),
        })
    }
}

/// What connects a program to the app at `program`, its own path.
pub fn lines(program: &str) -> Lines {
    let entry = serde_json::json!({
        "mcpServers": { SERVER_NAME: { "command": program, "args": [crate::args::MCP] } },
    });
    Lines {
        // The quoted `--` reaches Claude Code on every shell: PowerShell
        // takes a bare one for itself where npm installed the program.
        claude_code: format!(
            "claude mcp add --scope user {SERVER_NAME} \"--\" {} {}",
            quoted(program),
            crate::args::MCP
        ),
        claude_desktop: serde_json::to_string_pretty(&entry).unwrap_or_default(),
    }
}

/// `path` as one word of a command line on this system.
fn quoted(path: &str) -> String {
    if cfg!(windows) {
        // A path on Windows holds no quote.
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// The app's own path, as a program from outside starts it. An AppImage
/// runs from a folder that goes with it, so its file counts.
pub fn own_program() -> Result<String, Failure> {
    let program = match std::env::var_os("APPIMAGE") {
        Some(image) => image.into(),
        None => std::env::current_exe().map_err(|err| Failure::new("io", err.to_string()))?,
    };
    Ok(program.display().to_string())
}

/// The tools the server offers: the same list as long as it runs.
fn tools() -> Vec<acw_mcp::Tool> {
    driven::tools()
        .into_iter()
        .map(|tool| acw_mcp::Tool {
            at_once: driven::AT_ONCE.contains(&tool.name.as_str()),
            name: tool.name,
            description: tool.description,
            input_schema: tool.input_schema,
        })
        .collect()
}

impl Bench {
    /// Starts or ends the server for programs from outside, as the switch
    /// and local-only mode say now (F-310, F-304), and tells the window. It
    /// answers once that is done, so a program is cut off when the switch
    /// says so.
    pub async fn follow_clients<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), Failure> {
        let clients = self.clients();
        let _one = clients.changing.lock().await;
        let bench = self.clone();
        let wanted = blocking(move || bench.read(|wb| wb.clients_may_connect())).await?;
        let running = {
            let mut book = clients.book();
            if wanted == book.running.is_some() {
                return Ok(());
            }
            book.error = None;
            book.running.take()
        };
        match running {
            Some(running) => self.end_clients(app, running).await,
            None => self.open_to_clients(app).await,
        }
        self.tell_window(app).await
    }

    /// The same off the main thread, for the app's start.
    pub fn follow_clients_in_background<R: Runtime>(&self, app: &AppHandle<R>) {
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn(async move {
            if let Err(err) = bench.follow_clients(&app).await {
                crate::report!("programs from outside cannot connect: {}", err.detail);
            }
        });
    }

    async fn open_to_clients<R: Runtime>(&self, app: &AppHandle<R>) {
        let clients = self.clients();
        let desk = Arc::clone(&clients.desk);
        let awaits = move |client| desk.waits_for_user(client);
        match Server::open(tools(), driven::GREETING, awaits).await {
            Ok((server, events)) => {
                let unkept = self.keep_way(&server).await;
                let (bench, handle) = (self.clone(), app.clone());
                let task =
                    tauri::async_runtime::spawn(async move { bench.serve(handle, events).await });
                let mut book = clients.book();
                book.unkept = unkept;
                book.running = Some(Running { server, task });
            }
            Err(err) => {
                crate::report!("programs from outside cannot connect: {err}");
                clients.book().error = Some(err.to_string());
            }
        }
    }

    /// Files the way into `server` in the OS keychain, or says why not.
    async fn keep_way(&self, server: &Server) -> Option<String> {
        let keychain = self.keychain_now()?;
        let session = acw_net::Secret::new(server.token().secret()).map(|token| acw_net::Session {
            port: server.port(),
            token,
        });
        let kept = blocking(move || keychain.save_session(&session?)).await;
        let why = match kept {
            Ok(Ok(())) => return None,
            Ok(Err(err)) => err.to_string(),
            Err(failure) => failure.detail,
        };
        crate::report!("the way in for programs is not in the keychain: {why}");
        Some(why)
    }

    /// Cuts every program off: no further call of theirs is taken, the work
    /// of one stops as by the user's Stop, and the server and its token end.
    async fn end_clients<R: Runtime>(&self, app: &AppHandle<R>, running: Running) {
        let clients = self.clients();
        running.task.abort();
        if clients.desk.working().is_some()
            && let Err(err) = self.stop_program(app).await
        {
            crate::report!("the program's work did not stop: {}", err.detail);
        }
        clients.desk.left(None);
        clients.book().connected.clear();
        let port = running.server.port();
        drop(running);
        self.forget_way(port);
    }

    /// Takes the way into the server on `port` out of the keychain, off the
    /// async runtime.
    fn forget_way(&self, port: u16) {
        let Some(keychain) = self.keychain_now() else {
            return;
        };
        tauri::async_runtime::spawn_blocking(move || {
            // The token opens nothing any more, so a failure costs nothing.
            let _ = keychain.forget_session(port);
        });
    }

    /// The app ends: no program works in it any more. The keychain gets
    /// two seconds to forget the way in.
    pub(crate) fn end_clients_for_good(&self) {
        let clients = self.clients();
        let Some(running) = clients.book().running.take() else {
            return;
        };
        running.task.abort();
        clients.desk.left(None);
        let port = running.server.port();
        drop(running);
        if let Some(keychain) = self.keychain_now() {
            let (done, forgot) = std::sync::mpsc::channel();
            std::thread::spawn(move || done.send(keychain.forget_session(port)));
            let _ = forgot.recv_timeout(LAST_WAIT);
        }
    }

    async fn tell_window<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), Failure> {
        let (bench, app) = (self.clone(), app.clone());
        blocking(move || bench.change(&app, |_, _| Ok(())).map(|_| ())).await?
    }

    /// Takes what the programs do, as it comes. It waits for nothing the
    /// user does or the workbench works on: a call that has to wait does so
    /// at the desk.
    async fn serve<R: Runtime>(self, app: AppHandle<R>, mut events: UnboundedReceiver<Event>) {
        let clients = self.clients();
        while let Some(event) = events.recv().await {
            match event {
                Event::Came(client) => {
                    clients.book().connected.insert(client.id, client);
                }
                Event::Left(id) => {
                    clients.book().connected.remove(&id);
                    clients.desk.left(Some(id));
                }
                Event::Called { client, call } => {
                    let hold = desk::hold(&client);
                    match clients.desk.take(client.id, call) {
                        Taken::Answered => {}
                        Taken::Waits(number) => self.let_go_later(number, hold),
                        Taken::Begins(call) => self.begin_work(&app, client, call),
                        Taken::Later(call) => self.begin_later(&app, client, call),
                    }
                    continue;
                }
            }
            let (bench, app) = (self.clone(), app.clone());
            tauri::async_runtime::spawn(async move {
                if let Err(err) = bench.tell_window(&app).await {
                    crate::report!("the window does not show who connected: {}", err.detail);
                }
            });
        }
    }

    /// Lets the call `number` go after `hold`, if it still waits then.
    fn let_go_later(&self, number: u64, hold: Duration) {
        let desk = Arc::clone(&self.clients().desk);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(hold).await;
            desk.let_go(number);
        });
    }

    /// `client` begins a piece of work with `call` as soon as the program
    /// before it has gone, which is most often the same one, started again.
    /// Where that one still works after [`GONE_WITHIN`], the call hears so.
    fn begin_later<R: Runtime>(&self, app: &AppHandle<R>, client: Client, call: acw_mcp::Call) {
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn(async move {
            let desk = Arc::clone(&bench.clients().desk);
            let until = tokio::time::Instant::now() + GONE_WITHIN;
            while desk.working().is_some() && tokio::time::Instant::now() < until {
                tokio::time::sleep(LOOKS_AGAIN).await;
            }
            match desk.take(client.id, call) {
                Taken::Begins(call) => bench.begin_work(&app, client, call),
                Taken::Later(call) => {
                    let _ = call.answer(Answer::text(desk::ANOTHER_WORKS, true));
                }
                Taken::Waits(number) => bench.let_go_later(number, desk::hold(&client)),
                Taken::Answered => {}
            }
        });
    }

    /// `client` begins a piece of work with `call`: its turn starts, or the
    /// call says why not.
    fn begin_work<R: Runtime>(&self, app: &AppHandle<R>, client: Client, call: acw_mcp::Call) {
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn_blocking(move || {
            let mut call = Some(call);
            let started = bench.start_program(&app, |wb, at| {
                wb.client_begins(client.id, &driven::shown_name(&client.name), &mut call, at)
            });
            match started {
                Ok(number) => {
                    // It may have gone, or been cut off, while the
                    // workbench was busy: nobody would end its work then.
                    let clients = bench.clients();
                    if !clients.book().connected.contains_key(&client.id) {
                        clients.desk.left(Some(client.id));
                    }
                    bench.let_go_later(number, desk::hold(&client));
                }
                Err(failure) => {
                    if let Some(call) = call {
                        let _ = call.answer(Answer::text(why_not(&failure), true));
                    }
                }
            }
        });
    }
}

/// How long a program's work waits for the one before it to go. The server
/// gives a line that ended five seconds to answer its open calls.
const GONE_WITHIN: Duration = Duration::from_secs(8);

/// How often it looks.
const LOOKS_AGAIN: Duration = Duration::from_millis(200);

/// How long the app's end waits for the keychain.
const LAST_WAIT: Duration = Duration::from_secs(2);

/// No program can connect: the switch is off, or local-only mode is on.
pub(crate) fn clients_off() -> Failure {
    Failure::new("clients_off", "no program can connect now")
}

/// Why no work begins, for the program.
fn why_not(failure: &Failure) -> String {
    match failure.code {
        "no_project" => "No project is open in AI CAD Workbench. Ask the user to open or make one \
                         in the app, then call start_work again."
            .into(),
        _ => format!(
            "The app does not take up work now: {}. Tell the user, and call start_work again once \
             that is settled.",
            failure.detail
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_name_the_app_itself_and_no_token() {
        let lines = lines("/opt/AI CAD/it's here/app");
        let word = if cfg!(windows) {
            "\"/opt/AI CAD/it's here/app\""
        } else {
            r"'/opt/AI CAD/it'\''s here/app'"
        };
        assert_eq!(
            lines.claude_code,
            format!("claude mcp add --scope user ai-cad-workbench \"--\" {word} --mcp")
        );
        let desktop: serde_json::Value = serde_json::from_str(&lines.claude_desktop).unwrap();
        assert_eq!(
            desktop["mcpServers"]["ai-cad-workbench"],
            serde_json::json!({ "command": "/opt/AI CAD/it's here/app", "args": ["--mcp"] })
        );
    }

    #[test]
    fn the_slice_says_why_nobody_can_connect() {
        let clients = Clients::default();
        let state = |on, local_only| clients.view(on, local_only).state;
        assert_eq!(state(false, false), ServerState::Off);
        assert_eq!(state(true, false), ServerState::Starting);
        assert_eq!(state(true, true), ServerState::LocalOnly);
        clients.book().error = Some("no port".into());
        assert_eq!(state(true, false), ServerState::Failed);
        assert_eq!(clients.view(true, false).error.as_deref(), Some("no port"));
        assert_eq!(clients.view(false, false).error, None);
    }
}
