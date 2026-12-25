//! Looks after sessions without attaching to them. Nothing here starts a server.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::client::check_version;
use crate::protocol::name::Name;
use crate::protocol::{ClientMsg, SOCKET, dir};

/// How long a server may take to end.
const TIMEOUT: Duration = Duration::from_secs(5);
/// The pause between two attempts to connect.
const RETRY: Duration = Duration::from_millis(10);

/// The sessions in `dir` that are running, sorted.
pub fn list(dir: &Path) -> io::Result<Vec<Name>> {
    let mut names = dir::sessions(dir)?;
    names.retain(|name| UnixStream::connect(socket(dir, name)).is_ok());
    Ok(names)
}

/// Ends the session `name` in `dir`, returning once it takes no more clients.
pub fn kill(dir: &Path, name: &Name) -> io::Result<()> {
    let path = socket(dir, name);
    let mut stream = UnixStream::connect(&path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
            io::Error::new(error.kind(), format!("no session named {name}"))
        }
        _ => error,
    })?;
    check_version(&stream)?;
    ClientMsg::Kill.write(&mut stream)?;
    let deadline = Instant::now() + TIMEOUT;
    while UnixStream::connect(&path).is_ok() {
        if Instant::now() >= deadline {
            let reason = format!("the session {name} did not end");
            return Err(io::Error::new(io::ErrorKind::TimedOut, reason));
        }
        thread::sleep(RETRY);
    }
    Ok(())
}

fn socket(dir: &Path, name: &Name) -> PathBuf {
    dir.join(name.as_str()).join(SOCKET)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::net::UnixListener;

    use super::*;
    use crate::protocol::{ServerMsg, VERSION};

    /// A new runtime directory, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("emaki-{name}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        /// Listens as the server of the session `name` would.
        fn serve(&self, name: &str) -> UnixListener {
            fs::create_dir(self.0.join(name)).unwrap();
            UnixListener::bind(self.0.join(name).join(SOCKET)).unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn name(name: &str) -> Name {
        name.parse().unwrap()
    }

    #[test]
    fn only_running_sessions_are_listed() {
        let scratch = Scratch::new("control-list");
        let _work = scratch.serve("work");
        let _main = scratch.serve("main");
        // One that has ended, and one that was never served.
        drop(scratch.serve("ended"));
        fs::create_dir(scratch.0.join("empty")).unwrap();
        assert_eq!(list(&scratch.0).unwrap(), [name("main"), name("work")]);
    }

    #[test]
    fn killing_what_is_not_running_fails() {
        let scratch = Scratch::new("control-absent");
        drop(scratch.serve("ended"));
        for absent in ["ended", "never"] {
            let error = kill(&scratch.0, &name(absent)).unwrap_err();
            assert_eq!(error.to_string(), format!("no session named {absent}"));
        }
        assert!(!scratch.0.join("never").exists());
    }

    /// Kills a server of `version` that ends on the first message, and returns
    /// that message.
    fn killed(scratch: &str, version: u32) -> (io::Result<()>, Option<ClientMsg>) {
        let scratch = Scratch::new(scratch);
        let listener = scratch.serve("work");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            drop(listener);
            ServerMsg::Version(version).write(&mut stream).unwrap();
            ClientMsg::read(&mut stream).unwrap()
        });
        let killed = kill(&scratch.0, &name("work"));
        (killed, server.join().unwrap())
    }

    #[test]
    fn the_server_is_told_to_end() {
        let (killed, told) = killed("control-kill", VERSION);
        killed.unwrap();
        assert_eq!(told, Some(ClientMsg::Kill));
    }

    #[test]
    fn a_server_of_another_version_is_left_alone() {
        let (killed, told) = killed("control-version", VERSION + 1);
        assert!(killed.unwrap_err().to_string().contains("protocol"));
        assert_eq!(told, None);
    }
}
