//! The app's `--mcp` start: it carries MCP messages between the program
//! that started it, such as Claude Code, and the app's window (F-310,
//! AD-26). It opens no window of its own, and knows nothing of the
//! messages: the server in the window's process answers them.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Shutdown;

use acw_net::{Keychain, Session};

use crate::startup::EXIT_FAILED;

/// What the program that started this shows when there is no app to reach.
const NOT_OPEN: &str = "AI CAD Workbench takes no programs now. Open the app, and turn on \"Let \
other programs work in the app\" in its settings. Then connect again: in Claude Code, /mcp.";

/// Runs the bridge until one side ends, and answers the exit code.
pub fn run() -> i32 {
    let way = Keychain::system().session().map_err(|err| err.to_string());
    let ended = way.and_then(|way| {
        let way = way.ok_or_else(|| NOT_OPEN.to_string())?;
        carry(&way, io::stdin(), io::stdout())
    });
    match ended {
        Ok(()) => 0,
        Err(why) => {
            // Standard output is the program's; this goes to its log.
            crate::report!("{why}");
            EXIT_FAILED
        }
    }
}

/// Carries what `from` says to the app's server, and its answers to `to`,
/// until either ends.
pub fn carry(
    way: &Session,
    from: impl Read + Send + 'static,
    to: impl Write,
) -> Result<(), String> {
    let (path, protocol) = acw_mcp::LINE;
    let line = acw_net::line::open(way, path, protocol).map_err(|err| match err {
        acw_net::line::LineError::Gone(_) => NOT_OPEN.to_string(),
        refused => refused.to_string(),
    })?;
    let back = line.try_clone().map_err(|err| err.to_string())?;
    // It ends with the process: a read from standard input cannot be cut
    // short.
    std::thread::spawn(move || {
        let _ = lines(from, &line);
        // The program is done, and the server closes the line.
        let _ = line.shutdown(Shutdown::Write);
    });
    lines(back, to).map_err(|err| format!("the connection to AI CAD Workbench broke: {err}"))
}

/// Copies whole lines, and passes each on at once.
fn lines(from: impl Read, mut to: impl Write) -> io::Result<()> {
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    loop {
        line.clear();
        if from.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        to.write_all(&line)?;
        to.flush()?;
    }
}
