//! The backend's PTY, wrapped for three things it does differently: a failed
//! resize must not end the process, the owner must hear that the pane is gone,
//! and graphics commands must be taken out of the output.

use std::fs::File;
use std::io;
use std::process::ExitStatus;
use std::sync::Arc;

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite, Pty};
use polling::{Event, PollMode, Poller};
use rustix::termios::{Winsize, tcsetwinsize};

use super::PaneEvent;
use super::graphics::{Filter, OnCommand};
use super::listener::OnEvent;

pub(super) struct PanePty {
    pty: Pty,
    /// Reads the PTY's file in place of `pty`.
    reader: Filter<File>,
    on_event: OnEvent,
    /// The child's status, once the event loop has collected it.
    status: Option<ExitStatus>,
}

impl PanePty {
    pub(super) fn new(pty: Pty, on_event: OnEvent, on_command: OnCommand) -> io::Result<Self> {
        // A second descriptor of the same open file, so it does not block either.
        let reader = Filter::new(pty.file().try_clone()?, on_command);
        Ok(Self {
            pty,
            reader,
            on_event,
            status: None,
        })
    }
}

impl Drop for PanePty {
    /// The event loop owns the PTY and drops it after its last read, whatever
    /// made it stop, so this is sent once and after all output. `pty` is
    /// dropped afterwards, which hangs up the child and waits for it.
    fn drop(&mut self) {
        (self.on_event)(PaneEvent::Exited(self.status));
    }
}

impl EventedReadWrite for PanePty {
    type Reader = Filter<File>;
    type Writer = <Pty as EventedReadWrite>::Writer;

    unsafe fn register(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        // SAFETY: the caller's obligation is passed on unchanged; the sources
        // belong to `self.pty`, which lives as long as `self`.
        unsafe { self.pty.register(poll, interest, mode) }
    }

    fn reregister(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        self.pty.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.pty.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        &mut self.reader
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.pty.writer()
    }
}

impl EventedPty for PanePty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        let event = self.pty.next_child_event();
        if let Some(ChildEvent::Exited(status)) = &event {
            self.status = *status;
        }
        event
    }
}

impl OnResize for PanePty {
    fn on_resize(&mut self, size: WindowSize) {
        let winsize = Winsize {
            ws_row: size.num_lines,
            ws_col: size.num_cols,
            ws_xpixel: size.num_cols.saturating_mul(size.cell_width),
            ws_ypixel: size.num_lines.saturating_mul(size.cell_height),
        };
        // A failure leaves the program with its old size, which it survives.
        let _ = tcsetwinsize(self.pty.file(), winsize);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use alacritty_terminal::tty::{self, Options, Shell};
    use rustix::termios::tcgetwinsize;

    use super::*;

    fn size(cols: u16, rows: u16) -> WindowSize {
        WindowSize {
            num_cols: cols,
            num_lines: rows,
            cell_width: 0,
            cell_height: 0,
        }
    }

    fn start(script: &str) -> (PanePty, Receiver<PaneEvent>) {
        let options = Options {
            shell: Some(Shell::new(
                "/bin/sh".into(),
                vec!["-c".into(), script.into()],
            )),
            ..Options::default()
        };
        let pty = tty::new(&options, size(80, 24), 0).unwrap();
        let (tx, rx) = channel();
        let on_event: OnEvent = Arc::new(move |event| {
            // The test may drop the receiver before the PTY.
            let _ = tx.send(event);
        });
        (PanePty::new(pty, on_event, Box::new(|_| {})).unwrap(), rx)
    }

    #[test]
    fn resize_reaches_the_kernel() {
        let (mut pty, _events) = start("sleep 60");
        pty.on_resize(WindowSize {
            cell_width: 10,
            cell_height: 20,
            ..size(100, 30)
        });
        let winsize = tcgetwinsize(pty.pty.file()).unwrap();
        assert_eq!((winsize.ws_col, winsize.ws_row), (100, 30));
        assert_eq!((winsize.ws_xpixel, winsize.ws_ypixel), (1000, 600));
    }

    #[test]
    fn drop_reports_the_collected_status_once() {
        let (mut pty, events) = start("exit 3");
        let deadline = Instant::now() + Duration::from_secs(10);
        while pty.next_child_event().is_none() {
            assert!(Instant::now() < deadline, "the child did not exit");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(events.try_recv().is_err());

        drop(pty);
        let Ok(PaneEvent::Exited(Some(status))) = events.try_recv() else {
            panic!("no exit status");
        };
        assert_eq!(status.code(), Some(3));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn drop_of_a_running_child_has_no_status() {
        let (pty, events) = start("sleep 60");
        drop(pty);
        assert_eq!(events.try_recv(), Ok(PaneEvent::Exited(None)));
    }
}
