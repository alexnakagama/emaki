//! The server process: one session behind a socket, for as long as it lasts.

use std::fs::{self, File, TryLockError};
use std::io;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::Arc;

use crate::protocol::SOCKET;
use crate::server::core::Settings;
use crate::server::{runtime, socket};
use crate::term::{PaneOptions, Size};

/// Held by the server for as long as it runs.
const LOCK: &str = "lock";

/// Runs a session in a view of `size`, listening in `dir` until it ends. Returns
/// at once if another server is doing so. Panes find the socket in `EMAKI`.
/// A reload reads the settings with `load`.
pub fn run(
    dir: &Path,
    mut options: PaneOptions,
    settings: Settings,
    size: Size,
    load: runtime::Load,
) -> io::Result<()> {
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(LOCK))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    let path = dir.join(SOCKET);
    // With the lock held, a socket here was left by a server that is gone.
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(&path)?;
    let socket_variable = ("EMAKI".into(), path.to_string_lossy().into_owned());
    options.env.push(socket_variable);
    let served = runtime::start(options, settings, size, load)
        .and_then(|server| socket::serve(listener, Arc::new(server)));
    // Removed before the lock is released, so never another server's.
    let removed = fs::remove_file(&path);
    served.and(removed)
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::protocol::{ClientMsg, ServerMsg, VERSION};
    use crate::term::testing::Host;

    const VIEW: Size = Size { cols: 80, rows: 24 };
    const WAIT: Duration = Duration::from_secs(10);

    fn no_reload() -> io::Result<(PaneOptions, Settings)> {
        Err(io::Error::other("no reload"))
    }

    fn options(script: &str) -> PaneOptions {
        PaneOptions {
            command: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
            cwd: None,
            env: Vec::new(),
            scrollback: 100,
            highlight: Default::default(),
        }
    }

    fn connect(path: &Path) -> UnixStream {
        let deadline = Instant::now() + WAIT;
        loop {
            match UnixStream::connect(path) {
                Ok(stream) => return stream,
                Err(error) => assert!(Instant::now() < deadline, "{error}"),
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn one_server_serves_the_directory_until_the_session_ends() {
        let dir: PathBuf =
            std::env::temp_dir().join(format!("emaki-daemon-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join(SOCKET);
        // As left by a server that was killed.
        drop(UnixListener::bind(&path).unwrap());

        let (done, returned) = channel();
        let served = dir.clone();
        let script = r#"test -S "$EMAKI" && echo found; read line"#;
        thread::spawn(move || {
            let settings = Settings::default();
            done.send(run(&served, options(script), settings, VIEW, no_reload))
        });

        let mut stream = connect(&path);
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let hello = ClientMsg::Hello {
            version: VERSION,
            size: VIEW,
            takeover: false,
        };
        hello.write(&mut stream).unwrap();
        let mut host = Host::new(VIEW);
        let found = |host: &mut Host| {
            let cells = host.snapshot().cells;
            let text: String = cells.iter().map(|cell| cell.ch).collect();
            text.contains("found")
        };
        while !found(&mut host) {
            match ServerMsg::read(&mut stream).expect("no message") {
                Some(ServerMsg::Version(_)) => {}
                Some(ServerMsg::Frame(bytes)) => {
                    host.feed(&bytes);
                    ClientMsg::Ack.write(&mut stream).unwrap();
                }
                other => panic!("{other:?}"),
            }
        }

        // A second server gives way and leaves the first alone.
        let second = options("exit 0");
        run(&dir, second, Settings::default(), VIEW, no_reload).unwrap();
        assert!(path.exists());

        ClientMsg::Input(b"\r".to_vec()).write(&mut stream).unwrap();
        returned.recv_timeout(WAIT).unwrap().unwrap();
        assert!(!path.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
