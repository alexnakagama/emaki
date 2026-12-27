//! Runs the real binary in a host terminal of its own, as a user would.

use std::fs;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use emaki::protocol::{ClientMsg, SOCKET};
use emaki::term::{
    CellSize, Color, ColourId, Colours, CursorShape, CursorStyle, Modes, MouseModes, PaneEvent,
    PaneInput, PaneOptions, PaneScreen, Reports, Rgb, Screen, Size, Snapshot, Underline, spawn,
};

const WAIT: Duration = Duration::from_secs(10);
const SIZE: Size = Size { cols: 80, rows: 24 };
const PROMPT: &str = "ready>";

/// Shows that the terminal is as it was: what was on screen before is back, and
/// the line discipline is cooked.
const SCRIPT: &str = r#"
    echo before
    # Set here because a shell that is not interactive drops it.
    export PS1='ready>'
    "$BIN" $SESSION
    case $(stty -a) in
        *-icanon* | *-echo\ *) echo still-raw ;;
        *) echo cooked ;;
    esac
    sleep 60
"#;

/// A runtime directory of its own, whose sessions are ended when dropped.
struct Runtime(PathBuf);

impl Runtime {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("emaki-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn socket(&self, name: &str) -> PathBuf {
        self.0.join("emaki").join(name).join(SOCKET)
    }

    fn config(&self) -> PathBuf {
        self.0.join(".config/emaki/config.toml")
    }

    /// Writes the configuration that `emaki` reads here.
    fn configure(&self, text: &str) {
        let path = self.config();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Runs `emaki` with `args`, without a terminal.
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_emaki"))
            .args(args)
            .env("XDG_RUNTIME_DIR", &self.0)
            .output()
            .unwrap()
    }

    /// What `emaki ls` prints.
    fn list(&self) -> String {
        let output = self.run(&["ls"]);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Starts `emaki` in a new terminal.
    fn attach(&self) -> Host {
        self.attach_to("")
    }

    /// Starts `emaki <name>` in a new terminal, or `emaki` if `name` is empty.
    /// `name` may be a flag instead.
    fn attach_to(&self, name: &str) -> Host {
        let dir = self.0.to_str().unwrap();
        let env = [
            ("BIN", env!("CARGO_BIN_EXE_emaki")),
            ("SESSION", name),
            ("XDG_RUNTIME_DIR", dir),
            // Set if the tests run inside emaki; empty counts as unset.
            ("EMAKI", ""),
            // For the session's shell, without the user's settings.
            ("SHELL", "/bin/sh"),
            ("HOME", dir),
            // Empty, so that the file is looked for under `HOME`.
            ("XDG_CONFIG_HOME", ""),
            ("ENV", ""),
        ];
        let options = PaneOptions {
            command: Some(("/bin/sh".into(), vec!["-c".into(), SCRIPT.into()])),
            cwd: None,
            env: env.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
            scrollback: 0,
            highlight: Default::default(),
        };
        let mouse = Arc::new(Mutex::new(Vec::new()));
        let seen = mouse.clone();
        let on_event = move |event| {
            if let PaneEvent::Mouse(modes) = event {
                seen.lock().unwrap().push(modes);
            }
        };
        let (input, screen) = spawn(options, SIZE, on_event).unwrap();
        Host {
            input,
            screen,
            mouse,
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // A failed test must not leave a server behind.
        let sessions = fs::read_dir(self.0.join("emaki")).into_iter().flatten();
        for session in sessions.flatten() {
            if let Ok(mut stream) = UnixStream::connect(session.path().join(SOCKET)) {
                let _ = ClientMsg::Kill.write(&mut stream);
                // Closed once the server has read it.
                let _ = stream.read_to_end(&mut Vec::new());
            }
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The terminal a client runs in.
struct Host {
    input: PaneInput,
    screen: PaneScreen,
    /// Every change of its mouse modes, as of the last snapshot.
    mouse: Arc<Mutex<Vec<MouseModes>>>,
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

    fn wait_until_gone(&mut self, unwanted: &str) {
        let deadline = Instant::now() + WAIT;
        while self.text().contains(unwanted) {
            assert!(
                Instant::now() < deadline,
                "still {unwanted:?} on screen:\n{}",
                self.text()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn modes(&mut self) -> Modes {
        let mut snapshot = Snapshot::default();
        self.screen.snapshot(&mut snapshot);
        snapshot.modes
    }

    fn cursor_style(&mut self) -> Option<CursorStyle> {
        let mut snapshot = Snapshot::default();
        self.screen.snapshot(&mut snapshot);
        snapshot.cursor_style
    }

    fn wait_for_cursor_style(&mut self, wanted: Option<CursorStyle>) {
        let deadline = Instant::now() + WAIT;
        while self.cursor_style() != wanted {
            assert!(
                Instant::now() < deadline,
                "{:?}, not {wanted:?}, on screen:\n{}",
                self.cursor_style(),
                self.text()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// What the terminal was last asked to report of the mouse, and how.
    fn mouse(&mut self) -> (Reports, bool) {
        self.modes();
        let seen = self.mouse.lock().unwrap();
        let modes = seen.last().copied().unwrap_or_default();
        (modes.reports, modes.sgr)
    }

    fn wait_for_mouse(&mut self, wanted: (Reports, bool)) {
        let deadline = Instant::now() + WAIT;
        while self.mouse() != wanted {
            assert!(
                Instant::now() < deadline,
                "{:?}, not {wanted:?}, on screen:\n{}",
                self.mouse(),
                self.text()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// The number at the start of the top row, as `seq` wrote it.
    fn top_number(&mut self) -> Option<u32> {
        self.text().split_whitespace().next()?.parse().ok()
    }

    fn wait_for_top(&mut self, wanted: u32) {
        let deadline = Instant::now() + WAIT;
        while self.top_number() != Some(wanted) {
            assert!(
                Instant::now() < deadline,
                "no {wanted} at the top:\n{}",
                self.text()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_for_modes(&mut self, wanted: Modes) {
        let deadline = Instant::now() + WAIT;
        while self.modes() != wanted {
            assert!(
                Instant::now() < deadline,
                "{:?}, not {wanted:?}, on screen:\n{}",
                self.modes(),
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
    while runtime.socket("main").exists() {
        assert!(Instant::now() < deadline, "the socket is still there");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn named_sessions_are_independent() {
    let runtime = Runtime::new("named");
    let mut main = runtime.attach();
    main.wait_for(PROMPT);
    main.type_in("echo in-$((1 + 1))\r");
    main.wait_for("in-2");

    let mut work = runtime.attach_to("work");
    work.wait_for(PROMPT);
    assert!(!work.text().contains("in-2"));
    assert!(runtime.socket("main").exists());
    assert!(runtime.socket("work").exists());
    work.type_in("exit\r");
    work.wait_for_end("[exited: work]");

    // The other goes on, and its client was not replaced.
    main.type_in("echo still-$((6 * 7))\r");
    main.wait_for("still-42");
    main.type_in("\x02d");
    main.wait_for_end("[detached]");
}

#[test]
fn sessions_are_listed_and_killed() {
    let runtime = Runtime::new("list");
    assert_eq!(runtime.list(), "");
    let mut main = runtime.attach();
    main.wait_for(PROMPT);
    let mut work = runtime.attach_to("work");
    work.wait_for(PROMPT);
    assert_eq!(runtime.list(), "main\nwork\n");

    let killed = runtime.run(&["kill", "work"]);
    assert!(killed.status.success(), "{killed:?}");
    // Already gone when `kill` returns.
    assert_eq!(runtime.list(), "main\n");
    work.wait_for_end("[exited: work]");

    let again = runtime.run(&["kill", "work"]);
    assert_eq!(again.status.code(), Some(1));
    let error = String::from_utf8(again.stderr).unwrap();
    assert!(error.contains("no session named work"), "{error}");
}

#[test]
fn a_session_is_controlled_from_outside() {
    let runtime = Runtime::new("control");
    let absent = runtime.run(&["run", "main", "open"]);
    assert_eq!(absent.status.code(), Some(1));
    let error = String::from_utf8(absent.stderr).unwrap();
    assert!(error.contains("no session named main"), "{error}");

    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    // It stays, so that its output does.
    let script = "echo out-$((6 * 7)); sleep 60";
    let opened = runtime.run(&["run", "main", "open-right", "--", "/bin/sh", "-c", script]);
    assert!(opened.status.success(), "{opened:?}");
    assert!(opened.stdout.is_empty() && opened.stderr.is_empty());
    host.wait_for("out-42");

    let unknown = runtime.run(&["run", "main", "fly"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(!unknown.stderr.is_empty(), "{unknown:?}");
    let bare = runtime.run(&["run", "main", "open", "--"]);
    assert_eq!(bare.status.code(), Some(2));
}

#[test]
fn pastes_are_text_and_the_host_has_the_panes_modes_until_it_is_left() {
    let runtime = Runtime::new("modes");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    // Pastes are marked whether or not the program asked for that.
    let marked = Modes {
        bracketed_paste: true,
        focus_events: true,
        ..Modes::default()
    };
    host.wait_for_modes(marked);
    host.wait_for_mouse((Reports::Drags, true));
    // Typed, this would detach.
    host.type_in("\x1b[200~\x02d\x1b[201~");
    // Drops whatever the paste left on the line.
    host.type_in("\x05\x15echo $((6 * 7))\r");
    host.wait_for("42");

    host.type_in("printf '\\033[?1h\\033='\r");
    host.wait_for_modes(Modes {
        app_cursor: true,
        app_keypad: true,
        ..marked
    });
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
    assert_eq!(host.modes(), Modes::default());
    assert_eq!(host.mouse(), (Reports::Off, false));
}

#[test]
fn kitty_keys_reach_the_pane_and_the_prefix_still_works() {
    let runtime = Runtime::new("kitty");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    let marked = Modes {
        bracketed_paste: true,
        focus_events: true,
        ..Modes::default()
    };
    host.type_in("printf '\\033[>1u'\r");
    host.wait_for_modes(Modes {
        keyboard: 1,
        ..marked
    });
    host.type_in("cat -v\r");
    // Shift+Enter, then Enter to end the line.
    host.type_in("\x1b[13;2u\r");
    host.wait_for("^[[13;2u");
    // `Ctrl-b`, as the protocol writes it.
    host.type_in("\x1b[98;5u");
    host.type_in("d");
    host.wait_for_end("[detached]");
    assert_eq!(host.modes(), Modes::default());
}

#[test]
fn the_hosts_focus_reports_reach_a_program_that_asked() {
    let runtime = Runtime::new("focus");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    // Its output on screen means the server has seen the mode.
    host.type_in("printf '\\033[?1004h'; echo ready-$((6 * 7)); cat -v\r");
    host.wait_for("ready-42");
    // One at a time: of two read together only the last counts.
    host.type_in("\x1b[O");
    host.wait_for("^[[O");
    host.type_in("\x1b[I");
    host.wait_for("^[[O^[[I");
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
}

#[test]
fn cursor_style_is_the_panes_until_the_session_is_left() {
    let runtime = Runtime::new("cursor");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    assert_eq!(host.cursor_style(), None);
    host.type_in("printf '\\033[6 q'\r");
    host.wait_for_cursor_style(Some(CursorStyle {
        shape: CursorShape::Bar,
        blinking: false,
    }));
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
    assert_eq!(host.cursor_style(), None);
}

#[test]
fn a_link_of_a_pane_reaches_the_host() {
    let runtime = Runtime::new("link");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in(concat!(
        r"printf '\033]8;id=a;https://example.com\033\\link\033]8;;\033\\\n'",
        "\r",
    ));
    let deadline = Instant::now() + WAIT;
    loop {
        let mut snapshot = Snapshot::default();
        host.screen.snapshot(&mut snapshot);
        let linked = snapshot.cells.iter().filter(|cell| {
            let link = cell.link.as_ref();
            link.is_some_and(|link| link.id() == "a" && link.uri() == "https://example.com")
        });
        if linked.map(|cell| cell.ch).collect::<String>() == "link" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no link on screen:\n{}",
            host.text()
        );
        thread::sleep(Duration::from_millis(10));
    }
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
}

#[test]
fn an_underline_colour_of_a_pane_reaches_the_host() {
    let runtime = Runtime::new("underline");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in(concat!(
        r"printf '\033[4:3;58:2::1:2:3mwavy\033[0m\n'",
        "\r",
    ));
    let deadline = Instant::now() + WAIT;
    loop {
        let mut snapshot = Snapshot::default();
        host.screen.snapshot(&mut snapshot);
        let coloured = snapshot.cells.iter().filter(|cell| {
            cell.attrs.underline == Some(Underline::Curly)
                && cell.attrs.underline_color == Color::Rgb(1, 2, 3)
        });
        if coloured.map(|cell| cell.ch).collect::<String>() == "wavy" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no coloured underline on screen:\n{}",
            host.text()
        );
        thread::sleep(Duration::from_millis(10));
    }
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
}

#[test]
fn a_colour_query_gets_the_colour_of_the_host() {
    let runtime = Runtime::new("colour");
    let mut host = runtime.attach();
    let mut colours = Colours::default();
    let background = Rgb {
        r: 0x12,
        g: 0x34,
        b: 0x56,
    };
    colours.set(ColourId::Background, background);
    // What the client's query waits for.
    host.input.set_colours(&colours);
    host.wait_for(PROMPT);
    // Shows the 24 bytes of the answer without its escape and BEL.
    host.type_in(concat!(
        r"stty raw -echo; printf '\033]11;?\007'; ",
        r"head -c 24 | tr -d '\033\007'; stty sane",
        "\r",
    ));
    host.wait_for("]11;rgb:1212/3434/5656");
    // The host's own reply was not typed at the prompt.
    assert_eq!(host.text().matches("rgb:").count(), 1, "{}", host.text());
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
}

#[test]
fn a_program_learns_its_size_in_pixels_from_the_hosts_cell() {
    let runtime = Runtime::new("pixel");
    let mut host = runtime.attach();
    host.input.set_cell(CellSize {
        width: 10,
        height: 20,
    });
    host.wait_for(PROMPT);
    // Shows the 12 bytes of the answer without its escape. The pane has a row
    // less than the host, for the bar.
    host.type_in(concat!(
        r"stty raw -echo; printf '\033[14t'; ",
        r"head -c 12 | tr -d '\033'; stty sane",
        "\r",
    ));
    host.wait_for("[4;460;800t");
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
}

#[test]
fn the_mouse_is_left_to_the_host_if_so_configured() {
    let runtime = Runtime::new("no-mouse");
    runtime.configure("mouse = false\n");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
    assert_eq!(host.mouse(), (Reports::Off, false));
    let seen = host.mouse.lock().unwrap();
    assert!(seen.iter().all(|modes| modes.reports == Reports::Off));
}

#[test]
fn the_wheel_shows_history_until_a_key() {
    let runtime = Runtime::new("wheel");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("seq 100\r");
    host.wait_for("100\nready>");
    let top = host.top_number().unwrap();
    // The wheel turned up over the first cell.
    host.type_in("\x1b[<64;1;1M");
    host.wait_for_top(top - 3);
    assert!(!host.text().contains("100"));
    // Sent after the view moved, so that it is read while browsing.
    host.type_in("x");
    host.wait_for("100\nready>x");
    host.type_in("\x15exit\r");
    host.wait_for_end("[exited]");
}

#[test]
fn two_clients_starting_at_once_share_one_session() {
    let runtime = Runtime::new("race");
    let mut first = runtime.attach();
    let mut second = runtime.attach();
    first.wait_for(PROMPT);
    second.wait_for(PROMPT);
    second.type_in("exit\r");
    first.wait_for_end("[exited]");
    second.wait_for_end("[exited]");
}

#[test]
fn attaching_with_d_detaches_the_others() {
    let runtime = Runtime::new("takeover");
    let mut first = runtime.attach();
    first.wait_for(PROMPT);
    let mut second = runtime.attach_to("-d");
    first.wait_for_end("[detached]");
    second.wait_for(PROMPT);
    second.type_in("exit\r");
    second.wait_for_end("[exited]");
}

#[test]
fn the_configured_prefix_is_used() {
    let runtime = Runtime::new("prefix");
    runtime.configure("prefix = \"ctrl-a\"\n");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("\x01d");
    host.wait_for_end("[detached]");
}

#[test]
fn a_key_opens_its_program() {
    let runtime = Runtime::new("program-keys");
    // The pane stays, so that its output does.
    runtime.configure(
        "[keys]\n\
         g = { open = [\"/bin/sh\", \"-c\", \"echo out-$((6 * 7)); sleep 60\"] }\n\
         m = { open = [\"/nonexistent\"] }\n",
    );
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("\x02g");
    host.wait_for("out-42");

    // Back to the shell, which the notice is then cleared by typing at.
    host.type_in("\x02h");
    host.type_in("\x02m");
    host.wait_for("could not start");
    host.type_in("echo typed-$((2 * 3))\r");
    host.wait_until_gone("could not start");
    host.wait_for("typed-6");
}

#[test]
fn a_kept_program_stays_until_enter() {
    let runtime = Runtime::new("keep");
    runtime.configure(
        "[keys]\n\
         g = { open = [\"/bin/sh\", \"-c\", \"echo key-$((6 * 7)); exit 3\"], keep = true }\n",
    );
    let mut host = runtime.attach();
    host.wait_for(PROMPT);

    let bare = runtime.run(&["run", "--keep", "main", "open"]);
    assert_eq!(bare.status.code(), Some(2));

    let script = "echo cli-$((6 * 7)); exit 3";
    let opened = runtime.run(&[
        "run",
        "--keep",
        "main",
        "open-right",
        "--",
        "/bin/sh",
        "-c",
        script,
    ]);
    assert!(opened.status.success(), "{opened:?}");
    host.wait_for("cli-42");
    host.wait_for("exited 3");
    host.type_in("\r");
    host.wait_until_gone("cli-42");
    host.wait_until_gone("exited 3");
    host.type_in("echo first-$((2 * 3))\r");
    host.wait_for("first-6");

    host.type_in("\x02g");
    host.wait_for("key-42");
    host.wait_for("exited 3");
    host.type_in("\r");
    host.wait_until_gone("key-42");
    host.wait_until_gone("exited 3");
    host.type_in("echo second-$((2 * 4))\r");
    host.wait_for("second-8");
}

#[test]
fn a_finished_program_runs_again() {
    let runtime = Runtime::new("rerun");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);

    // The exit status is the number of the run, so that the notice of one
    // run is not taken for that of another.
    let runs = runtime.0.join("runs");
    let script = format!(
        "echo >> '{0}'; n=$(($(wc -l < '{0}'))); echo ran-$n; exit $n",
        runs.display()
    );
    let opened = runtime.run(&[
        "run",
        "--keep",
        "main",
        "open-right",
        "--",
        "/bin/sh",
        "-c",
        &script,
    ]);
    assert!(opened.status.success(), "{opened:?}");
    host.wait_for("ran-1");
    host.wait_for("exited 1");

    host.type_in("\x02a");
    host.wait_for("ran-2");
    host.wait_for("exited 2");

    let rerun = runtime.run(&["run", "main", "rerun"]);
    assert!(rerun.status.success(), "{rerun:?}");
    host.wait_for("ran-3");
    host.wait_for("exited 3");

    host.type_in("\r");
    host.wait_until_gone("ran-3");
    host.wait_until_gone("exited 3");
    host.type_in("echo after-$((2 * 3))\r");
    host.wait_for("after-6");
}

#[test]
fn a_bad_file_stops_the_server_from_starting() {
    let runtime = Runtime::new("bad-config");
    runtime.configure("prefix = \"a\"\n");
    let mut host = runtime.attach();
    host.wait_for("cooked");
    // The message is longer than a row.
    let text = host.text().replace('\n', "");
    let path = runtime.config();
    assert!(text.contains(path.to_str().unwrap()), "{text}");
    assert!(!runtime.socket("main").exists());
}

#[test]
fn a_running_session_is_reached_past_a_broken_file() {
    let runtime = Runtime::new("broken-config");
    let mut first = runtime.attach();
    first.wait_for(PROMPT);
    first.type_in("\x02d");
    first.wait_for_end("[detached]");

    runtime.configure("nonsense");
    let mut second = runtime.attach();
    second.wait_for(PROMPT);
    second.type_in("exit\r");
    second.wait_for_end("[exited]");
}

#[test]
fn the_bar_offers_the_help_which_the_next_key_closes() {
    let runtime = Runtime::new("help");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.wait_for("ctrl-b ? help");
    // The bar has the row the shell does without.
    host.type_in("stty size\r");
    host.wait_for("23 80");

    host.type_in("\x02?");
    host.wait_for("Panes  splitting the screen");
    host.wait_for("open / right / below");
    // The last group, so the whole box fits.
    host.wait_for("Session  keeps running when detached");
    host.wait_for("detach");
    host.type_in("x");
    host.wait_until_gone("splitting the screen");
    host.type_in("echo $((6 * 7))\r");
    // Had the key reached the shell, it would be before the command.
    host.wait_for("ready>echo $((6 * 7))\n42");
    host.type_in("exit\r");
    host.wait_for_end("[exited]");
}

#[test]
fn the_prefix_shows_its_keys_and_an_empty_workspace_the_way_out() {
    let runtime = Runtime::new("hints");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("\x02");
    host.wait_for("all keys");
    host.type_in("2");
    host.wait_for("Empty workspace");
    host.wait_for("ctrl-b c  open a pane");
    host.wait_until_gone("all keys");
    host.type_in("\x021");
    host.wait_for(PROMPT);
    host.type_in("exit\r");
    host.wait_for_end("[exited]");
}

#[test]
fn without_the_status_bar_the_shell_has_every_row() {
    let runtime = Runtime::new("no-bar");
    runtime.configure("status-bar = false\n");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("stty size\r");
    host.wait_for("24 80");
    assert!(!host.text().contains("ctrl-b ? help"));
    host.type_in("exit\r");
    host.wait_for_end("[exited]");
}

#[test]
fn a_new_pane_starts_in_the_directory_of_the_focused_one() {
    let runtime = Runtime::new("cwd");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("mkdir ~/here; cd ~/here; echo moved-$((6 * 7))\r");
    host.wait_for("moved-42");
    host.type_in("\x02c");
    host.type_in("echo in-${PWD##*/}\r");
    host.wait_for("in-here");
}

#[test]
fn splitting_keeps_both_panes_on_screen() {
    let runtime = Runtime::new("split");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("echo left-$((6 * 7))\r");
    host.wait_for("left-42");
    host.type_in("\x02s");
    host.type_in("echo right-$((6 * 7))\r");
    host.wait_for("right-42");
    assert!(host.text().contains("left-42"));
    // The first shell, under the bar and left of the line.
    host.type_in("\x02h");
    host.type_in("stty size\r");
    host.wait_for("23 40");
}

#[test]
fn zoom_fills_the_screen_with_one_pane_and_gives_the_split_back() {
    let runtime = Runtime::new("zoom");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.type_in("echo left-$((6 * 7))\r");
    host.wait_for("left-42");
    host.type_in("\x02s");
    host.type_in("echo right-$((6 * 7))\r");
    host.wait_for("right-42");
    host.type_in("\x02z");
    host.wait_for("ZOOM");
    host.wait_until_gone("left-42");
    host.type_in("stty size\r");
    host.wait_for("23 80");
    host.type_in("\x02z");
    host.wait_for("left-42");
    host.wait_until_gone("ZOOM");
}

#[test]
fn a_workspace_out_of_sight_is_marked_until_it_is_shown() {
    let runtime = Runtime::new("marks");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    // A bell outranks the prompt that is printed after it.
    for (command, mark) in [("printf '\\a'", "1!"), ("echo", "1*")] {
        host.type_in(&format!("sleep 1; {command}\r"));
        host.wait_for(&format!("sleep 1; {command}"));
        host.type_in("\x02J");
        host.wait_for(mark);
        host.type_in("\x02K");
        host.wait_until_gone(mark);
    }
}

#[test]
fn reload_applies_the_file() {
    let runtime = Runtime::new("reload");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);
    host.wait_for("ctrl-b ? help");

    runtime.configure("prefix = \"ctrl-a\"\nstatus-bar = false\n");
    host.type_in("\x02r");
    host.wait_for("Settings reloaded");
    // The row of the bar is the shell's now.
    host.type_in("stty size\r");
    host.wait_for("24 80");
    host.type_in("\x01d");
    host.wait_for_end("[detached]");
}

#[test]
fn reload_keeps_the_settings_past_a_broken_file() {
    let runtime = Runtime::new("reload-broken");
    let mut host = runtime.attach();
    host.wait_for(PROMPT);

    runtime.configure("nonsense");
    host.type_in("\x02r");
    host.wait_for("nonsense");
    host.type_in("echo $((6 * 7))\r");
    host.wait_until_gone("nonsense");
    // The key that cleared the error reached the shell too.
    host.wait_for("ready>echo $((6 * 7))\n42");
    host.type_in("\x02d");
    host.wait_for_end("[detached]");
}
