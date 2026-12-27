//! Starting a pane, and the side of it that takes input.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::tty::{self, Options, Shell};

use super::cwd;
use super::listener::{Listener, OnEvent};
use super::pty::PanePty;
use super::screen::{self, PaneScreen};
use super::{CellSize, Colours, PaneEvent, PaneOptions, Paste, Size};

/// The handle that sends a pane its input. It never locks the terminal, so it
/// belongs on the core thread. Dropping it closes the pane.
pub struct PaneInput {
    sender: EventLoopSender,
    bracketed: Arc<AtomicBool>,
    focus_events: Arc<AtomicBool>,
    rung: Arc<AtomicBool>,
    watched: Arc<AtomicBool>,
    /// Answers the program's colour queries.
    listener: Listener,
    /// How the current paste is sent, chosen at its start.
    pasting: Pasting,
    /// The child's process id.
    pid: u32,
}

#[derive(Default)]
struct Pasting {
    bracketed: bool,
    /// The last text ended in `\r`, so a `\n` next belongs to it.
    after_cr: bool,
    /// The latest focus report, held until a marked paste ends.
    focus: Option<bool>,
}

impl Pasting {
    /// Ends lines as typing would, with `\r`.
    fn returns(&mut self, mut text: Vec<u8>) -> Vec<u8> {
        text.retain_mut(|byte| {
            let after_cr = std::mem::replace(&mut self.after_cr, *byte == b'\r');
            if *byte != b'\n' {
                return true;
            }
            *byte = b'\r';
            !after_cr
        });
        text
    }
}

impl PaneInput {
    /// The directory the pane's program is in: that of the foreground process,
    /// or else of the pane's child. `None` if neither can be read.
    pub fn cwd(&self) -> Option<PathBuf> {
        cwd::of(self.pid)
    }

    /// Lets the next bell be reported.
    pub fn heard(&self) {
        self.rung.store(false, Ordering::Release);
    }

    /// Asks for the next output to be reported as `Activity`.
    pub fn watch(&self) {
        self.watched.store(true, Ordering::Release);
    }

    /// Tells the pane whether its program's images can be shown, which they
    /// cannot at first. A program is told of support only if so.
    pub fn set_graphics(&self, supported: bool) {
        self.listener.set_graphics(supported);
    }

    /// Tells the pane the host terminal's colours, and answers the queries that
    /// have waited for them.
    pub fn set_colours(&self, colours: &Colours) {
        self.listener.set_colours(colours);
    }

    /// Tells the pane the size of a cell, for programs that ask in pixels.
    pub fn set_cell(&self, cell: CellSize) {
        self.listener.set_cell(cell);
    }

    /// Queues bytes for the program without blocking.
    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        // The backend hangs on an empty write.
        if !bytes.is_empty() {
            // Fails only once the pane is gone, when no one is reading.
            let _ = self.sender.send(Msg::Input(bytes.into()));
        }
    }

    /// Queues a piece of a paste: between markers if the program asked for
    /// them, and otherwise as if typed.
    pub fn paste(&mut self, part: Paste) {
        match part {
            Paste::Start => {
                self.pasting = Pasting {
                    bracketed: self.bracketed.load(Ordering::Acquire),
                    after_cr: false,
                    focus: None,
                };
                if self.pasting.bracketed {
                    self.write(*b"\x1b[200~");
                }
            }
            Paste::Text(text) if self.pasting.bracketed => self.write(text),
            Paste::Text(text) => {
                let text = self.pasting.returns(text);
                self.write(text);
            }
            Paste::End => {
                let ended = std::mem::take(&mut self.pasting);
                if ended.bracketed {
                    self.write(*b"\x1b[201~");
                }
                if let Some(focused) = ended.focus {
                    self.focus(focused);
                }
            }
        }
    }

    /// Tells the program it gained or lost the focus, if it asked to be told.
    /// During a marked paste only the latest is kept, to follow the paste.
    pub fn focus(&mut self, focused: bool) {
        if self.pasting.bracketed {
            self.pasting.focus = Some(focused);
        } else if self.focus_events.load(Ordering::Acquire) {
            self.write(if focused { *b"\x1b[I" } else { *b"\x1b[O" });
        }
    }
}

impl Drop for PaneInput {
    fn drop(&mut self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

/// Runs a program in a new PTY.
///
/// `on_event` is called from the pane's thread, at times with the terminal
/// locked, so it must not block.
pub fn spawn(
    options: PaneOptions,
    size: Size,
    on_event: impl Fn(PaneEvent) + Send + Sync + 'static,
) -> io::Result<(PaneInput, PaneScreen)> {
    let on_event: OnEvent = Arc::new(on_event);
    let size = screen::clamp(size);

    let mut env = HashMap::from([
        ("TERM".to_owned(), "xterm-256color".to_owned()),
        ("COLORTERM".to_owned(), "truecolor".to_owned()),
    ]);
    env.extend(options.env);
    let tty_options = Options {
        shell: options
            .command
            .map(|(program, args)| Shell::new(program, args)),
        working_directory: options.cwd,
        drain_on_exit: true,
        env,
    };
    // The window id only fills variables meant for X11 clients.
    let pty = tty::new(
        &tty_options,
        screen::window_size(size, CellSize::default()),
        0,
    )?;

    let pid = pty.child().id();

    let listener = Listener::new(on_event.clone());
    let screen = PaneScreen::new(
        size,
        options.scrollback,
        options.highlight,
        listener.clone(),
    );
    let images = screen.images();
    let commands = listener.clone();
    let on_command = Box::new(move |body: &[u8]| commands.command(&images, body));
    let event_loop = EventLoop::new(
        screen.term(),
        listener.clone(),
        PanePty::new(pty, on_event, on_command)?,
        tty_options.drain_on_exit,
        false,
    )?;
    let sender = event_loop.channel();
    // Set before the thread starts, so no reply to the program is lost.
    let _ = listener.sender().set(sender.clone());
    // Not joined: the thread's result holds the PTY, whose drop waits for the
    // child, and that must not happen on our thread.
    drop(event_loop.spawn());

    let input = PaneInput {
        sender,
        bracketed: listener.bracketed(),
        focus_events: listener.focus_events(),
        rung: listener.rung(),
        watched: listener.watched(),
        listener,
        pasting: Pasting::default(),
        pid,
    };
    Ok((input, screen))
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::mpsc::{Receiver, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::term::{ColourId, Rgb, Screen, Snapshot};

    const TIMEOUT: Duration = Duration::from_secs(10);

    fn options(script: &str) -> PaneOptions {
        PaneOptions {
            command: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
            cwd: None,
            env: Vec::new(),
            scrollback: 100,
            highlight: Default::default(),
        }
    }

    fn start(script: &str) -> (PaneInput, PaneScreen, Receiver<PaneEvent>) {
        let (tx, rx) = channel();
        let size = Size { cols: 80, rows: 24 };
        let (input, screen) = spawn(options(script), size, move |event| {
            // The test may drop the receiver before the pane ends.
            let _ = tx.send(event);
        })
        .unwrap();
        (input, screen, rx)
    }

    fn text(screen: &mut PaneScreen) -> String {
        let mut snapshot = Snapshot::default();
        screen.snapshot(&mut snapshot);
        snapshot
            .cells
            .chunks(snapshot.size.cols.into())
            .map(|row| {
                let row: String = row.iter().map(|cell| cell.ch).collect();
                row.trim_end().to_owned() + "\n"
            })
            .collect()
    }

    fn wait_for(screen: &mut PaneScreen, wanted: &str) {
        let deadline = Instant::now() + TIMEOUT;
        while !text(screen).contains(wanted) {
            assert!(Instant::now() < deadline, "no {wanted:?} on screen");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn background() -> Colours {
        let mut colours = Colours::default();
        let colour = Rgb {
            r: 0x12,
            g: 0x34,
            b: 0x56,
        };
        colours.set(ColourId::Background, colour);
        colours
    }

    /// Prints `asked`, sends an OSC 11 query and shows the 24 bytes of the reply
    /// as text, without its escape.
    const ASK: &str = "stty raw -echo; printf '\\033]11;?\\007asked '; \
        head -c 24 | tr -d '\\033\\007'; sleep 60";

    const ANSWER: &str = "]11;rgb:1212/3434/5656";

    #[test]
    fn a_colour_query_is_answered() {
        // The colours are set before the query is sent.
        let (input, mut screen, _events) = start(&format!("read line; {ASK}"));
        input.set_colours(&background());
        input.write("\n");
        wait_for(&mut screen, ANSWER);
    }

    #[test]
    fn a_colour_query_waits_for_the_colours() {
        let (input, mut screen, _events) = start(ASK);
        // Printed after the query, so it has been read by now.
        wait_for(&mut screen, "asked");
        input.set_colours(&background());
        wait_for(&mut screen, ANSWER);
    }

    /// Everything sent up to and including `Exited`.
    fn until_exit(events: &Receiver<PaneEvent>) -> Vec<PaneEvent> {
        let mut seen = Vec::new();
        while !matches!(seen.last(), Some(PaneEvent::Exited(_))) {
            seen.push(events.recv_timeout(TIMEOUT).expect("no exit"));
        }
        seen
    }

    #[test]
    fn graphics_queries_are_answered_only_if_images_work() {
        // A query for graphics, then one for the device's attributes. The reply
        // to the first is as long as asked for, and comes first.
        let ask = "stty raw -echo; read line; \
            printf '\\033_Ga=q,i=9,e=T,U=1\\033\\\\\\033[casked '; \
            head -c 5 | tr -d '\\033'; sleep 60";
        for (supported, wanted) in [(true, "asked _Gi="), (false, "asked [?6c")] {
            let (input, mut screen, _events) = start(ask);
            input.set_graphics(supported);
            input.write("\n");
            wait_for(&mut screen, wanted);
        }
    }

    /// Drawing while the program ends makes the reader wait for the terminal,
    /// which is when its last output was once lost. Many runs, to hit that.
    #[test]
    fn the_last_output_survives_the_exit() {
        let mut snapshot = Snapshot::default();
        for run in 0..400 {
            let (_input, mut screen, events) = start("echo last-words");
            let deadline = Instant::now() + TIMEOUT;
            while !matches!(events.try_recv(), Ok(PaneEvent::Exited(_))) {
                assert!(Instant::now() < deadline, "no exit");
                screen.snapshot(&mut snapshot);
            }
            screen.snapshot(&mut snapshot);
            let text: String = snapshot.cells.iter().map(|cell| cell.ch).collect();
            assert!(text.contains("last-words"), "lost on run {run}");
        }
    }

    #[test]
    fn input_reaches_the_program() {
        let (input, mut screen, _events) =
            start("read line; echo \"$line:$TERM:$COLORTERM\"; sleep 60");
        input.write("");
        input.write("hi\n");
        wait_for(&mut screen, "hi:xterm-256color:truecolor");
    }

    /// What the program reads from a paste, in hex. `modes` is printed first.
    /// `tr` evens out the spacing, which is wider in the `od` of macOS.
    fn pasted(modes: &str, count: usize, parts: &[Paste], wanted: &str) {
        let script = format!(
            "stty raw -echo; printf '{modes}ready '; head -c {count} | od -An -tx1 | tr -s ' '; sleep 60"
        );
        let (mut input, mut screen, _events) = start(&script);
        wait_for(&mut screen, "ready");
        for part in parts {
            input.paste(part.clone());
        }
        wait_for(&mut screen, wanted);
    }

    fn text_part(text: &str) -> Paste {
        Paste::Text(text.into())
    }

    #[test]
    fn a_paste_is_marked_for_a_program_that_asked() {
        let parts = [Paste::Start, text_part("a\n"), Paste::End];
        let wanted = "1b 5b 32 30 30 7e 61 0a 1b 5b 32 30 31 7e";
        pasted("\\033[?2004h", 14, &parts, wanted);
    }

    #[test]
    fn an_unmarked_paste_ends_lines_with_returns() {
        let parts = [
            Paste::Start,
            text_part("a\r"),
            text_part("\nb\n\nc\r\n"),
            Paste::End,
            // Shows that nothing else was sent.
            Paste::Start,
            text_part("z"),
        ];
        pasted("", 8, &parts, "61 0d 62 0d 0d 63 0d 7a");
    }

    #[test]
    fn focus_is_told_to_a_program_that_asked() {
        let script = "stty raw -echo; printf '\\033[?1004hready '; \
            head -c 6 | od -An -tx1 | tr -s ' '; sleep 60";
        let (mut input, mut screen, _events) = start(script);
        wait_for(&mut screen, "ready");
        input.focus(true);
        input.focus(false);
        wait_for(&mut screen, "1b 5b 49 1b 5b 4f");
    }

    #[test]
    fn focus_is_not_told_to_a_program_that_did_not_ask() {
        let script =
            "stty raw -echo; printf 'ready '; head -c 1 | od -An -tx1 | tr -s ' '; sleep 60";
        let (mut input, mut screen, _events) = start(script);
        wait_for(&mut screen, "ready");
        input.focus(true);
        input.focus(false);
        input.write("z");
        wait_for(&mut screen, "7a");
    }

    #[test]
    fn focus_waits_for_the_end_of_a_paste() {
        let script = "stty raw -echo; printf '\\033[?1004h\\033[?2004hready '; \
            head -c 16 | od -An -tx1 | tr -s ' '; sleep 60";
        let (mut input, mut screen, _events) = start(script);
        wait_for(&mut screen, "ready");
        input.paste(Paste::Start);
        input.focus(true);
        input.focus(false);
        input.paste(text_part("a"));
        input.paste(Paste::End);
        // Only the latest report, after the closing marker.
        wait_for(
            &mut screen,
            "1b 5b 32 30 30 7e 61 1b 5b 32 30 31 7e 1b 5b 4f",
        );
    }

    #[test]
    fn exit_is_reported_after_the_last_output() {
        let (_input, mut screen, events) = start("echo bye; exit 7");
        let seen = until_exit(&events);
        let Some(PaneEvent::Exited(Some(status))) = seen.last() else {
            panic!("no exit status");
        };
        assert_eq!(status.code(), Some(7));
        assert!(text(&mut screen).contains("bye"));
    }

    #[test]
    fn resize_reaches_the_program() {
        let (input, mut screen, _events) = start("read line; stty size; sleep 60");
        screen.resize(Size {
            cols: 100,
            rows: 30,
        });
        input.write("\n");
        wait_for(&mut screen, "30 100");
    }

    #[test]
    fn the_size_in_pixels_is_answered() {
        let script = "stty raw -echo; printf 'ready '; \
            head -c 1 >/dev/null; printf '\\033[14t'; head -c 12 | tr -d '\\033'; \
            head -c 1 >/dev/null; printf '\\033[14t'; head -c 13 | tr -d '\\033'; sleep 60";
        let (input, mut screen, _events) = start(script);
        wait_for(&mut screen, "ready");
        input.set_cell(CellSize {
            width: 10,
            height: 20,
        });
        input.write("a");
        wait_for(&mut screen, "[4;480;800t");

        screen.resize(Size {
            cols: 100,
            rows: 30,
        });
        input.write("b");
        wait_for(&mut screen, "[4;600;1000t");
    }

    #[test]
    fn dropping_the_input_ends_the_child() {
        let (input, mut screen, events) = start("echo pid=$$.; exec sleep 60");
        wait_for(&mut screen, ".");
        let text = text(&mut screen);
        let pid = text.split(['=', '.']).nth(1).unwrap().to_owned();

        drop(input);
        assert_eq!(until_exit(&events).last(), Some(&PaneEvent::Exited(None)));
        // `kill -0` succeeds until the child is gone and reaped.
        let deadline = Instant::now() + TIMEOUT;
        while Command::new("/bin/sh")
            .args(["-c", &format!("kill -0 {pid} 2>/dev/null")])
            .status()
            .unwrap()
            .success()
        {
            assert!(Instant::now() < deadline, "the child is still running");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Where a pane running `script` is once it has printed `ready`.
    fn directory_of(script: &str) -> Option<PathBuf> {
        let (input, mut screen, _events) = start(script);
        wait_for(&mut screen, "ready");
        input.cwd()
    }

    #[test]
    fn the_directory_is_that_of_the_foreground_job() {
        let script = "set -m; cd /; (cd /usr && echo ready && exec sleep 60)";
        let wanted = std::fs::canonicalize("/usr").unwrap();
        assert_eq!(directory_of(script), Some(wanted));
    }

    #[test]
    fn the_directory_follows_the_shell() {
        let script = "cd /usr && echo ready && read line";
        let wanted = std::fs::canonicalize("/usr").unwrap();
        assert_eq!(directory_of(script), Some(wanted));
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let mut options = options("");
        options.command = Some(("/nonexistent/program".into(), Vec::new()));
        let size = Size { cols: 80, rows: 24 };
        assert!(spawn(options, size, |_| {}).is_err());
    }

    #[test]
    fn a_flood_queues_one_dirty() {
        let (_input, _screen, events) =
            start("i=0; while [ $i -lt 2000 ]; do echo line $i; i=$((i+1)); done");
        let dirty = until_exit(&events)
            .iter()
            .filter(|event| **event == PaneEvent::Dirty)
            .count();
        assert_eq!(dirty, 1);
    }
}
