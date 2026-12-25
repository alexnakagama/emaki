//! Reaches the server, starting it in the background if there is none.

use std::fs::File;
use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::config;
use crate::protocol::SOCKET;
use crate::protocol::name::Name;
use crate::term::Size;

/// Where a server's errors go, beside its socket.
const LOG: &str = "server.log";
/// How long a server may take to accept.
const TIMEOUT: Duration = Duration::from_secs(5);
/// The least time between two starts, for a server that fails at once.
const RESTART: Duration = Duration::from_millis(200);
/// The pause between two attempts to connect.
const RETRY: Duration = Duration::from_millis(10);

/// Connects to the server of the session `name`, listening in `dir`. Without
/// one, starts this program as that server with a view of `size`.
pub fn connect(dir: &Path, name: &Name, size: Size) -> io::Result<UnixStream> {
    connect_or(dir, TIMEOUT, || start_server(dir, name, size))
}

fn start_server(dir: &Path, name: &Name, size: Size) -> io::Result<Child> {
    // The server reads it again, but only here can an error reach the terminal.
    config::load()?;
    let log = File::options()
        .append(true)
        .create(true)
        .open(dir.join(LOG))?;
    Command::new(std::env::current_exe()?)
        .args(["server", name.as_str()])
        .args([size.cols.to_string(), size.rows.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
}

fn connect_or(
    dir: &Path,
    timeout: Duration,
    mut start: impl FnMut() -> io::Result<Child>,
) -> io::Result<UnixStream> {
    let path = dir.join(SOCKET);
    let deadline = Instant::now() + timeout;
    let mut last: Option<(Child, Instant)> = None;
    loop {
        let error = match UnixStream::connect(&path) {
            Ok(stream) => return Ok(stream),
            Err(error) => error,
        };
        // No socket yet, or one that nothing listens on. Anything else will not
        // be mended by a server.
        let absent = matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        );
        if !absent || Instant::now() >= deadline {
            let log = dir.join(LOG);
            let reason = format!("no server: {error}; see {}", log.display());
            return Err(io::Error::new(error.kind(), reason));
        }
        // One that exited may have given way to a server that was ending.
        let restart = match &mut last {
            None => true,
            Some((server, started)) => started.elapsed() >= RESTART && server.try_wait()?.is_some(),
        };
        if restart {
            last = Some((start()?, Instant::now()));
        }
        thread::sleep(RETRY);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("emaki-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    /// Stands in for a server that gives up at once.
    fn exits() -> io::Result<Child> {
        Command::new("/bin/sh").args(["-c", "exit 0"]).spawn()
    }

    #[test]
    fn a_running_server_is_used_as_it_is() {
        let dir = temp_dir("connect-running");
        let _listener = UnixListener::bind(dir.join(SOCKET)).unwrap();
        connect_or(&dir, TIMEOUT, || panic!("started a server")).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_server_that_exited_is_started_again() {
        let dir = temp_dir("connect-again");
        // As left by a server that was killed.
        drop(UnixListener::bind(dir.join(SOCKET)).unwrap());
        let mut starts = 0;
        let mut listener = None;
        connect_or(&dir, TIMEOUT, || {
            starts += 1;
            if starts == 2 {
                fs::remove_file(dir.join(SOCKET))?;
                listener = Some(UnixListener::bind(dir.join(SOCKET))?);
            }
            exits()
        })
        .unwrap();
        assert_eq!(starts, 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failure_names_the_log() {
        let dir = temp_dir("connect-failure");
        let mut starts = 0;
        let error = connect_or(&dir, RESTART * 3, || {
            starts += 1;
            exits()
        })
        .unwrap_err();
        assert!(error.to_string().contains("server.log"), "{error}");
        assert!((2..=4).contains(&starts), "{starts} starts");
        fs::remove_dir_all(&dir).unwrap();
    }
}
