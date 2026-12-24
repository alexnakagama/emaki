//! Runs the real binary in a host terminal of its own, as a user would.

use std::fs;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use emaki::protocol::{ClientMsg, SOCKET, VERSION};
use emaki::term::{PaneInput, PaneOptions, PaneScreen, Screen, Size, Snapshot, spawn};

const WAIT: Duration = Duration::from_secs(10);
const SIZE: Size = Size { cols: 80, rows: 24 };
const PROMPT: &str = "ready>";

/// Shows that the terminal is as it was: what was on screen before is back, and
/// the line discipline is cooked.
const SCRIPT: &str = r#"
    echo before
    # Set here because a shell that is not interactive drops it.
    export PS1='ready>'
    "$BIN"
    case $(stty -a) in
        *-icanon* | *-echo\ *) echo still-raw ;;
        *) echo cooked ;;
    esac
    sleep 60
"#;

/// A runtime directory of its own, whose session is ended when dropped.
struct Runtime(PathBuf);

impl Runtime {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("emaki-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn socket(&self) -> PathBuf {
        self.0.join("emaki").join(SOCKET)
    }

    /// Starts `emaki` in a new terminal.
    fn attach(&self) -> Host {
        let dir = self.0.to_str().unwrap();
        let env = [
            ("BIN", env!("CARGO_BIN_EXE_emaki")),
            ("XDG_RUNTIME_DIR", dir),
            // Set if the tests run inside emaki; empty counts as unset.
            ("EMAKI", ""),
            // For the session's shell, without the user's settings.
            ("SHELL", "/bin/sh"),
            ("HOME", dir),
            ("ENV", ""),
        ];
        let options = PaneOptions {
            command: Some(("/bin/sh".into(), vec!["-c".into(), SCRIPT.into()])),
            cwd: None,
            env: env.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
            scrollback: 0,
        };
        let (input, screen) = spawn(options, SIZE, |_| {}).unwrap();
        Host { input, screen }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // A failed test must not leave its server behind.
        if let Ok(mut stream) = UnixStream::connect(self.socket()) {
            let hello = ClientMsg::Hello {
                version: VERSION,
                size: SIZE,
            };
            let _ = hello.write(&mut stream);
            let _ = ClientMsg::Input(b"\x15exit\r".to_vec()).write(&mut stream);
            thread::sleep(Duration::from_millis(200));
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The terminal a client runs in.
struct Host {
    input: PaneInput,
    screen: PaneScreen,
}

impl Host {
    fn text(&mut self) -> String {
        let mut snapshot = Snapshot::default();
        self.screen.snapshot(&mut snapshot);
        let rows = snapshot.cells.chunks(snapshot.size.cols.into());
        rows.map(|row| {
            let row: String = row.iter().map(|cell| cell.ch).collect();
            row.trim_end().to_owned() + "\n"
        })
        .collect()
    }

    fn wait_for(&mut self, wanted: &str) {
        let deadline = Instant::now() + WAIT;
        while !self.text().contains(wanted) {
            assert!(
                Instant::now() < deadline,
                "no {wanted:?} on screen:\n{}",
                self.text()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn type_in(&self, text: &str) {
        self.input.write(text.as_bytes().to_vec());
    }

    /// The client has left, saying why, and the terminal is as before.
    fn wait_for_end(&mut self, reason: &str) {
        self.wait_for("cooked");
        let text = self.text();
        assert!(
            text.starts_with(&format!("before\n{reason}\ncooked\n")),
            "{text}"
        );
    }
}

#[test]
fn a_session_survives_detaching_and_ends_with_its_shell() {
    let runtime = Runtime::new("detach");
    let mut first = runtime.attach();
    first.wait_for(PROMPT);
    first.type_in("echo $((6 * 7))\r");
    first.wait_for("42");
    // Attaching from inside would draw the session into itself.
    first.type_in("\"$BIN\"\r");
    first.wait_for("already inside emaki");
    first.type_in("\x02d");
    first.wait_for_end("[detached]");

    let mut second = runtime.attach();
    second.wait_for("42");
    second.type_in("exit\r");
    second.wait_for_end("[exited]");
    let deadline = Instant::now() + WAIT;
    while runtime.socket().exists() {
        assert!(Instant::now() < deadline, "the socket is still there");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn two_clients_starting_at_once_share_one_session() {
    let runtime = Runtime::new("race");
    let mut hosts = [runtime.attach(), runtime.attach()];
    // The later one replaces the earlier, whichever that is.
    let deadline = Instant::now() + WAIT;
    let replaced = loop {
        let texts = hosts.each_mut().map(Host::text);
        if let Some(index) = texts.iter().position(|text| text.contains("cooked")) {
            break index;
        }
        assert!(Instant::now() < deadline, "{texts:?}");
        thread::sleep(Duration::from_millis(10));
    };
    let [mut first, mut second] = hosts;
    if replaced == 1 {
        std::mem::swap(&mut first, &mut second);
    }
    first.wait_for_end("[detached]");
    second.wait_for(PROMPT);
    second.type_in("exit\r");
    second.wait_for_end("[exited]");
}
