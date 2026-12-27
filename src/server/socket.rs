//! Lets clients attach to a session over a Unix socket. Each connection has a
//! thread writing to it and one reading from it, so a slow client holds up
//! neither the core nor the render thread.

use std::io;
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::Errno;

use crate::protocol::{ClientMsg, ServerMsg, VERSION};
use crate::server::render::ToClient;
use crate::server::runtime::{ClientInput, Server};

/// How long a client may take to accept a write, or to say hello.
const TIMEOUT: Duration = Duration::from_secs(5);
/// The pause after a failed accept, which would likely fail again at once.
const RETRY: Duration = Duration::from_millis(100);

/// Serves the clients of `server` until its session ends and they have been
/// told so.
pub fn serve(listener: UnixListener, server: Arc<Server>) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    // `ended` becomes readable when the other end is dropped.
    let (ended, running) = UnixStream::pair()?;
    let session = Arc::clone(&server);
    thread::Builder::new().name("wait".into()).spawn(move || {
        session.wait();
        drop(running);
    })?;

    let mut connections: Vec<JoinHandle<()>> = Vec::new();
    loop {
        let mut ready = [
            PollFd::new(&listener, PollFlags::IN),
            PollFd::new(&ended, PollFlags::IN),
        ];
        match poll(&mut ready, None) {
            Ok(_) => {}
            Err(Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        }
        if !ready[1].revents().is_empty() {
            break;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                connections.retain(|connection| !connection.is_finished());
                let server = Arc::clone(&server);
                let connection = thread::Builder::new()
                    .name("client writer".into())
                    // An error ends this connection, which the client sees.
                    .spawn(move || _ = connect(stream, &server));
                // Without a thread the stream is dropped, and so closed.
                connections.extend(connection);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => thread::sleep(RETRY),
        }
    }
    // Closed first, so that new clients are refused and not left waiting.
    drop(listener);
    for connection in connections {
        // A panic has already been reported by the thread itself.
        let _ = connection.join();
    }
    Ok(())
}

/// Greets a client, attaches it and writes what the session sends it.
fn connect(stream: UnixStream, server: &Arc<Server>) -> io::Result<()> {
    // Inherited from the listener on some systems.
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    ServerMsg::Version(VERSION).write(&mut &stream)?;
    let (size, takeover) = match ClientMsg::read(&mut &stream)? {
        Some(ClientMsg::Hello {
            version,
            size,
            takeover,
        }) if version == VERSION => (size, takeover),
        Some(ClientMsg::Kill) => {
            server.end();
            return Ok(());
        }
        // Nothing is attached, so the view and the active client stay.
        Some(ClientMsg::Run { command, launch }) => {
            return ServerMsg::Ran(server.run(command, launch)).write(&mut &stream);
        }
        // The client has our version and reports the mismatch itself.
        _ => return Ok(()),
    };
    stream.set_read_timeout(None)?;

    let from = stream.try_clone()?;
    let (input, messages) = server.attach(size, takeover).split();
    let session = Arc::clone(server);
    thread::Builder::new()
        .name("client reader".into())
        .spawn(move || read(from, input, &session))?;
    for message in messages {
        let (message, last) = match message {
            ToClient::Frame(bytes) => (ServerMsg::Frame(bytes), false),
            ToClient::Detached => (ServerMsg::Detached, true),
            ToClient::Exited => (ServerMsg::Exited, true),
        };
        if message.write(&mut &stream).is_err() || last {
            break;
        }
    }
    // Ends the reader too, which detaches.
    stream.shutdown(Shutdown::Both)
}

/// Passes on what the client says until it disconnects or says something wrong.
/// Returning drops `input`, which detaches.
fn read(mut from: UnixStream, input: ClientInput, server: &Server) {
    while let Ok(Some(message)) = ClientMsg::read(&mut from) {
        match message {
            ClientMsg::Input(bytes) => input.input(bytes),
            ClientMsg::Resize(size) => input.resize(size),
            ClientMsg::Cell(cell) => input.set_cell(cell),
            ClientMsg::Ack => input.ack(),
            // Returning here would detach before the client is told of the end.
            ClientMsg::Kill => server.end(),
            ClientMsg::Hello { .. } | ClientMsg::Run { .. } => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, channel};

    use super::*;
    use crate::server::core::Settings;
    use crate::server::runtime::start;
    use crate::term::testing::Host;
    use crate::term::{PaneOptions, Size};

    const VIEW: Size = Size { cols: 80, rows: 24 };
    const WAIT: Duration = Duration::from_secs(10);

    /// A served session whose pane answers each line.
    struct Served {
        path: PathBuf,
        returned: Receiver<io::Result<()>>,
    }

    impl Served {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("emaki-{name}-{}", std::process::id()));
            let listener = UnixListener::bind(&path).unwrap();
            let script = "echo ready; while read line; do echo got:$line; done";
            let options = PaneOptions {
                command: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
                cwd: None,
                env: Vec::new(),
                scrollback: 100,
                highlight: Default::default(),
            };
            let server = Arc::new(
                start(options, Settings::default(), VIEW, || {
                    Err(io::Error::other("no reload"))
                })
                .unwrap(),
            );
            let (done, returned) = channel();
            thread::spawn(move || done.send(serve(listener, server)));
            Self { path, returned }
        }

        fn connect(&self) -> UnixStream {
            let stream = UnixStream::connect(&self.path).unwrap();
            stream.set_read_timeout(Some(WAIT)).unwrap();
            stream
        }

        /// Connects and says hello, joining any clients already there.
        fn attach(&self) -> Term {
            self.hello(false)
        }

        fn hello(&self, takeover: bool) -> Term {
            let stream = self.connect();
            assert_eq!(receive(&stream), Some(ServerMsg::Version(VERSION)));
            let mut term = Term {
                stream,
                host: Host::new(VIEW),
            };
            term.send(ClientMsg::Hello {
                version: VERSION,
                size: VIEW,
                takeover,
            });
            term
        }
    }

    impl Drop for Served {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    fn receive(mut stream: &UnixStream) -> Option<ServerMsg> {
        ServerMsg::read(&mut stream).expect("no message")
    }

    /// A connection and the terminal showing what it is sent.
    struct Term {
        stream: UnixStream,
        host: Host,
    }

    impl Term {
        fn send(&mut self, message: ClientMsg) {
            message.write(&mut self.stream).unwrap();
        }

        /// Shows frames until `wanted` is on the screen.
        fn wait_for(&mut self, wanted: &str) {
            loop {
                let cells = self.host.snapshot().cells;
                let text: String = cells.iter().map(|cell| cell.ch).collect();
                if text.contains(wanted) {
                    return;
                }
                match receive(&self.stream) {
                    Some(ServerMsg::Frame(bytes)) => {
                        self.host.feed(&bytes);
                        self.send(ClientMsg::Ack);
                    }
                    other => panic!("{other:?} with the screen: {text}"),
                }
            }
        }

        /// Skips frames and returns what follows them, checking that the
        /// connection is closed after it.
        fn last_message(&self) -> ServerMsg {
            loop {
                match receive(&self.stream).expect("closed without a last message") {
                    ServerMsg::Frame(_) => {}
                    last => {
                        // Reset rather than closed if an ack was left unread.
                        let after = ServerMsg::read(&mut &self.stream);
                        assert!(matches!(after, Ok(None) | Err(_)), "{after:?}");
                        return last;
                    }
                }
            }
        }
    }

    #[test]
    fn a_session_is_served_until_it_ends() {
        let served = Served::new("served");
        let mut term = served.attach();
        term.wait_for("ready");
        term.send(ClientMsg::Input(b"hello\r".to_vec()));
        term.wait_for("got:hello");
        term.send(ClientMsg::Resize(VIEW));
        term.send(ClientMsg::Input(b"\x02x".to_vec()));
        assert_eq!(term.last_message(), ServerMsg::Exited);
        served.returned.recv_timeout(WAIT).unwrap().unwrap();
    }

    #[test]
    fn a_disconnect_detaches() {
        let served = Served::new("disconnect");
        let mut first = served.attach();
        first.wait_for("ready");
        // Only our half is closed, so the answer can still be read.
        first.stream.shutdown(Shutdown::Write).unwrap();
        loop {
            match receive(&first.stream) {
                Some(ServerMsg::Frame(_)) => {}
                last => break assert_eq!(last, Some(ServerMsg::Detached)),
            }
        }
        served.attach().wait_for("ready");
    }

    #[test]
    fn a_new_client_joins_the_old_one() {
        let served = Served::new("join");
        let mut first = served.attach();
        first.wait_for("ready");
        let mut second = served.attach();
        second.wait_for("ready");
        second.send(ClientMsg::Input(b"hello\r".to_vec()));
        second.wait_for("got:hello");
        first.wait_for("got:hello");
    }

    #[test]
    fn a_takeover_detaches_the_old_client() {
        let served = Served::new("takeover");
        let mut first = served.attach();
        first.wait_for("ready");
        let mut second = served.hello(true);
        second.wait_for("ready");
        assert_eq!(first.last_message(), ServerMsg::Detached);
    }

    #[test]
    fn another_version_is_turned_away() {
        let served = Served::new("version");
        let mut stream = served.connect();
        assert_eq!(receive(&stream), Some(ServerMsg::Version(VERSION)));
        let hello = ClientMsg::Hello {
            version: VERSION + 1,
            size: VIEW,
            takeover: false,
        };
        hello.write(&mut stream).unwrap();
        assert_eq!(receive(&stream), None);
    }

    #[test]
    fn kill_in_place_of_hello_ends_the_session() {
        let served = Served::new("kill");
        let mut attached = served.attach();
        attached.wait_for("ready");
        let mut stream = served.connect();
        assert_eq!(receive(&stream), Some(ServerMsg::Version(VERSION)));
        ClientMsg::Kill.write(&mut stream).unwrap();
        // The attached client was not replaced, so it hears of the end.
        assert_eq!(attached.last_message(), ServerMsg::Exited);
        served.returned.recv_timeout(WAIT).unwrap().unwrap();
    }

    #[test]
    fn run_in_place_of_hello_is_answered() {
        let served = Served::new("run");
        let mut attached = served.attach();
        attached.wait_for("ready");
        let run = |command: &str| {
            let mut stream = served.connect();
            assert_eq!(receive(&stream), Some(ServerMsg::Version(VERSION)));
            let run = ClientMsg::Run {
                command: command.into(),
                launch: None,
            };
            run.write(&mut stream).unwrap();
            let reply = receive(&stream);
            assert_eq!(receive(&stream), None);
            reply
        };
        assert_eq!(run("zoom"), Some(ServerMsg::Ran(Ok(()))));
        let refused = Err("unknown command `nothing`".into());
        assert_eq!(run("nothing"), Some(ServerMsg::Ran(refused)));
        attached.send(ClientMsg::Input(b"hello\r".to_vec()));
        attached.wait_for("got:hello");
    }

    #[test]
    fn an_attached_client_can_end_the_session() {
        let served = Served::new("killed");
        let mut term = served.attach();
        term.wait_for("ready");
        term.send(ClientMsg::Kill);
        assert_eq!(term.last_message(), ServerMsg::Exited);
        served.returned.recv_timeout(WAIT).unwrap().unwrap();
    }

    #[test]
    fn a_shell_that_exits_ends_serving() {
        let served = Served::new("dropped");
        let mut term = served.attach();
        term.wait_for("ready");
        // The end of its input ends the shell.
        term.send(ClientMsg::Input(b"\x04".to_vec()));
        assert_eq!(term.last_message(), ServerMsg::Exited);
        served.returned.recv_timeout(WAIT).unwrap().unwrap();
    }
}
