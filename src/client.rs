//! The process in front of the user. It holds no session state.

pub mod connect;
pub mod control;
pub mod terminal;

use std::ffi::OsStr;
use std::io::{self, IsTerminal, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM, SIGWINCH};
use signal_hook::iterator::Signals;

use crate::client::terminal::Terminal;
use crate::protocol::name::Name;
use crate::protocol::{ClientMsg, ServerMsg, VERSION};
use crate::term::{CellSize, Size};

/// How long the server may take to greet us.
const GREETING: Duration = Duration::from_secs(5);

/// Why the client stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The session goes on without us.
    Detached,
    /// The session has ended.
    Exited,
    /// The connection closed without the server saying why.
    Lost,
}

/// Attaches the terminal on stdin and stdout to the session `name`, whose socket
/// is in `dir`, starting its server if needed. The terminal is restored on
/// return. `takeover` detaches the clients already there.
pub fn run(dir: &Path, name: &Name, takeover: bool) -> io::Result<End> {
    check(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        std::env::var_os("EMAKI").as_deref(),
    )?;
    // Caught from here on, so no change of size is missed.
    let mut signals = Signals::new([SIGWINCH, SIGTERM, SIGHUP, SIGINT])?;
    let size = terminal::size_of(io::stdout())?;
    let stream = connect::connect(dir, name, size)?;
    greet(&stream, size, terminal::cell_of(io::stdout()), takeover)?;

    // Restores the terminal when dropped, on every way out of here.
    let _terminal = Terminal::enter()?;
    let from = stream.try_clone()?;
    let to = Arc::new(Mutex::new(stream));
    // Set before we close the connection ourselves, to leave.
    let leaving = Arc::new(AtomicBool::new(false));

    let watching = signals.handle();
    thread::Builder::new().name("signals".into()).spawn({
        let (to, leaving) = (Arc::clone(&to), Arc::clone(&leaving));
        move || {
            for signal in signals.forever() {
                if signal != SIGWINCH {
                    leave(&to, &leaving);
                } else if let Ok(size) = terminal::size_of(io::stdout()) {
                    // First, so a pane's new size comes with the new cell.
                    send(&to, &ClientMsg::Cell(terminal::cell_of(io::stdout())));
                    send(&to, &ClientMsg::Resize(size));
                }
            }
        }
    })?;
    thread::Builder::new().name("stdin".into()).spawn({
        let (to, leaving) = (Arc::clone(&to), Arc::clone(&leaving));
        move || forward(io::stdin().lock(), &to, &leaving)
    })?;

    let end = show(from, &to, &mut io::stdout().lock(), &leaving);
    watching.close();
    end
}

/// Refuses to attach without a terminal, or from inside a session, which would
/// draw the session into itself.
fn check(is_terminal: bool, socket: Option<&OsStr>) -> io::Result<()> {
    let refuse = |reason| Err(io::Error::new(io::ErrorKind::Unsupported, reason));
    if socket.is_some_and(|socket| !socket.is_empty()) {
        return refuse("already inside emaki (unset EMAKI to force it)");
    }
    if !is_terminal {
        return refuse("stdin and stdout must be a terminal");
    }
    Ok(())
}

/// Checks the server's version, tells it ours and then the size of a cell.
fn greet(mut stream: &UnixStream, size: Size, cell: CellSize, takeover: bool) -> io::Result<()> {
    check_version(stream)?;
    let hello = ClientMsg::Hello {
        version: VERSION,
        size,
        takeover,
    };
    hello.write(&mut stream)?;
    ClientMsg::Cell(cell).write(&mut stream)
}

/// Reads the server's greeting, which must name our version.
fn check_version(mut stream: &UnixStream) -> io::Result<()> {
    stream.set_read_timeout(Some(GREETING))?;
    let version = match ServerMsg::read(&mut stream)? {
        Some(ServerMsg::Version(version)) => version,
        _ => return Err(io::Error::other("the server did not greet us")),
    };
    if version != VERSION {
        return Err(io::Error::other(format!(
            "the running server speaks protocol {version} and this client {VERSION}; \
             end its session first"
        )));
    }
    stream.set_read_timeout(None)
}

/// Writes one whole message, whichever thread it comes from. A failure means the
/// connection is gone, which the reading side reports.
fn send(to: &Mutex<UnixStream>, message: &ClientMsg) {
    let mut stream = to.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = message.write(&mut *stream);
}

/// Closes the connection, which the server takes as detaching.
fn leave(to: &Mutex<UnixStream>, leaving: &AtomicBool) {
    leaving.store(true, Ordering::SeqCst);
    let stream = to.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = stream.shutdown(Shutdown::Both);
}

/// Sends what is typed until the terminal closes.
fn forward(mut input: impl Read, to: &Mutex<UnixStream>, leaving: &AtomicBool) {
    let mut bytes = [0; 4096];
    loop {
        match input.read(&mut bytes) {
            Ok(0) => break,
            Ok(len) => send(to, &ClientMsg::Input(bytes[..len].to_vec())),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    leave(to, leaving);
}

/// Writes the server's frames, acknowledging each, until the session or the
/// connection ends.
fn show(
    mut from: UnixStream,
    to: &Mutex<UnixStream>,
    output: &mut impl Write,
    leaving: &AtomicBool,
) -> io::Result<End> {
    loop {
        match ServerMsg::read(&mut from) {
            Ok(Some(ServerMsg::Frame(bytes))) => {
                output.write_all(&bytes)?;
                output.flush()?;
                send(to, &ClientMsg::Ack);
            }
            Ok(Some(ServerMsg::Detached)) => return Ok(End::Detached),
            Ok(Some(ServerMsg::Exited)) => return Ok(End::Exited),
            // We closed it, so however reading failed, we have detached.
            _ if leaving.load(Ordering::SeqCst) => return Ok(End::Detached),
            _ => return Ok(End::Lost),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { cols: 80, rows: 24 };
    const CELL: CellSize = CellSize {
        width: 10,
        height: 20,
    };

    fn read(from: &mut UnixStream) -> Option<ClientMsg> {
        ClientMsg::read(from).unwrap()
    }

    #[test]
    fn attaching_needs_a_terminal_outside_a_session() {
        assert!(check(true, None).is_ok());
        // An empty `EMAKI` counts as unset.
        assert!(check(true, Some(OsStr::new(""))).is_ok());
        assert!(check(true, Some(OsStr::new("/run/socket"))).is_err());
        assert!(check(false, None).is_err());
    }

    #[test]
    fn a_server_of_another_version_is_refused() {
        let (client, mut server) = UnixStream::pair().unwrap();
        ServerMsg::Version(VERSION + 1).write(&mut server).unwrap();
        let error = greet(&client, SIZE, CELL, false).unwrap_err();
        assert!(error.to_string().contains("protocol"), "{error}");
        drop(client);
        assert_eq!(read(&mut server), None);
    }

    #[test]
    fn a_server_of_our_version_is_greeted() {
        let (client, mut server) = UnixStream::pair().unwrap();
        ServerMsg::Version(VERSION).write(&mut server).unwrap();
        greet(&client, SIZE, CELL, true).unwrap();
        let hello = ClientMsg::Hello {
            version: VERSION,
            size: SIZE,
            takeover: true,
        };
        assert_eq!(read(&mut server), Some(hello));
        assert_eq!(read(&mut server), Some(ClientMsg::Cell(CELL)));
    }

    /// Shows what a server says before closing the connection.
    fn shown(messages: &[ServerMsg], leaving: bool) -> (End, Vec<u8>, UnixStream) {
        let (client, mut server) = UnixStream::pair().unwrap();
        for message in messages {
            message.write(&mut server).unwrap();
        }
        server.shutdown(Shutdown::Write).unwrap();
        let to = Mutex::new(client.try_clone().unwrap());
        let mut output = Vec::new();
        let end = show(client, &to, &mut output, &AtomicBool::new(leaving)).unwrap();
        (end, output, server)
    }

    #[test]
    fn frames_are_written_then_acknowledged() {
        let frames = [
            ServerMsg::Frame(b"one".to_vec()),
            ServerMsg::Frame(b"two".to_vec()),
            ServerMsg::Detached,
        ];
        let (end, output, mut server) = shown(&frames, false);
        assert_eq!(end, End::Detached);
        assert_eq!(output, b"onetwo");
        assert_eq!(read(&mut server), Some(ClientMsg::Ack));
        assert_eq!(read(&mut server), Some(ClientMsg::Ack));
        assert_eq!(read(&mut server), None);
    }

    #[test]
    fn the_reason_for_ending_is_told_apart() {
        assert_eq!(shown(&[ServerMsg::Exited], false).0, End::Exited);
        assert_eq!(shown(&[], false).0, End::Lost);
        assert_eq!(shown(&[], true).0, End::Detached);
    }

    #[test]
    fn input_is_forwarded_and_its_end_detaches() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let leaving = AtomicBool::new(false);
        forward(&b"ls\r"[..], &Mutex::new(client), &leaving);
        assert_eq!(read(&mut server), Some(ClientMsg::Input(b"ls\r".to_vec())));
        assert_eq!(read(&mut server), None);
        assert!(leaving.load(Ordering::SeqCst));
    }
}
