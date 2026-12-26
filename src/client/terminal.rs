//! Borrows the host terminal and gives it back as it was, even after a panic.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::panic;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use rustix::termios::{OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr};

use crate::term::{CellSize, Size};

/// Switches to the alternate screen.
const ENTER: &[u8] = b"\x1b[?1049h";
/// Ends synchronized output, which would otherwise hide what follows, closes a
/// link that an update cut short would leave open, turns off the input modes a
/// frame may set, resets the colours and the cursor's style, shows it and leaves
/// the alternate screen, last because the host keeps keyboard flags per screen.
const LEAVE: &[u8] =
    b"\x1b[?2026l\x1b]8;;\x1b\\\x1b[?1006l\x1b[?1002l\x1b[?2004l\x1b[?1004l\x1b[?1l\x1b>\x1b[=0;1u\x1b[0m\x1b[0 q\x1b[?25h\x1b[?1049l";

/// For a terminal that does not know its size.
const FALLBACK: Size = Size { cols: 80, rows: 24 };

/// What `restore` needs. It is global so that the panic hook can reach it.
static SAVED: Mutex<Option<Saved>> = Mutex::new(None);

struct Saved {
    input: OwnedFd,
    output: File,
    termios: Termios,
}

/// The host terminal in raw mode on its alternate screen, until dropped.
#[derive(Debug)]
pub struct Terminal {
    output: OwnedFd,
}

impl Terminal {
    /// Takes over the terminal on stdin and stdout. Only one may be held.
    pub fn enter() -> io::Result<Self> {
        Self::enter_on(io::stdin(), io::stdout())
    }

    fn enter_on(input: impl AsFd, output: impl AsFd) -> io::Result<Self> {
        static HOOK: Once = Once::new();
        HOOK.call_once(|| {
            let next = panic::take_hook();
            // Restored first, so the message lands on the normal screen.
            panic::set_hook(Box::new(move |info| {
                restore();
                next(info);
            }));
        });

        let input = input.as_fd().try_clone_to_owned()?;
        let output = output.as_fd().try_clone_to_owned()?;
        let for_size = output.try_clone()?;
        let termios = tcgetattr(&input)?;
        let mut raw = termios.clone();
        raw.make_raw();

        let entered = {
            let mut held = saved();
            if held.is_some() {
                return Err(io::ErrorKind::ResourceBusy.into());
            }
            tcsetattr(&input, OptionalActions::Now, &raw)?;
            let saved = held.insert(Saved {
                input,
                output: File::from(output),
                termios,
            });
            saved.output.write_all(ENTER)
        };
        // Made after the lock is released: if entering failed, dropping it
        // restores what was changed.
        let terminal = Self { output: for_size };
        entered.map(|()| terminal)
    }

    pub fn size(&self) -> io::Result<Size> {
        size_of(&self.output)
    }
}

/// The size of the terminal behind `output`.
pub(super) fn size_of(output: impl AsFd) -> io::Result<Size> {
    let size = tcgetwinsize(output)?;
    if size.ws_col == 0 || size.ws_row == 0 {
        return Ok(FALLBACK);
    }
    Ok(Size {
        cols: size.ws_col,
        rows: size.ws_row,
    })
}

/// The size of a cell of the terminal behind `output`, 0 where it does not say.
pub(super) fn cell_of(output: impl AsFd) -> CellSize {
    let Ok(size) = tcgetwinsize(output) else {
        return CellSize::default();
    };
    CellSize {
        width: size.ws_xpixel.checked_div(size.ws_col).unwrap_or(0),
        height: size.ws_ypixel.checked_div(size.ws_row).unwrap_or(0),
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        restore();
    }
}

fn saved() -> MutexGuard<'static, Option<Saved>> {
    SAVED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives the terminal back, once. Errors are ignored: there is nothing left to
/// try, and the terminal may be gone.
fn restore() {
    let Some(mut saved) = saved().take() else {
        return;
    };
    let _ = saved.output.write_all(LEAVE);
    let _ = tcsetattr(&saved.input, OptionalActions::Now, &saved.termios);
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs::OpenOptions;
    use std::io::Read;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    use std::thread;

    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    use rustix::termios::{LocalModes, Winsize, tcsetwinsize};

    use super::*;

    /// The saved state is global, so the tests take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn turn() -> MutexGuard<'static, ()> {
        TURN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new pseudoterminal: the end that reads what is shown, and the tty.
    fn pty() -> (File, File) {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let tty = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OpenptFlags::NOCTTY.bits() as i32)
            .open(OsStr::from_bytes(name.as_bytes()))
            .unwrap();
        (File::from(master), tty)
    }

    fn read(master: &mut File, len: usize) -> Vec<u8> {
        let mut bytes = vec![0; len];
        master.read_exact(&mut bytes).unwrap();
        bytes
    }

    fn is_cooked(tty: &File) -> bool {
        let modes = tcgetattr(tty).unwrap().local_modes;
        modes.contains(LocalModes::ICANON | LocalModes::ECHO)
    }

    #[test]
    fn enter_takes_over_and_drop_gives_back() {
        let _turn = turn();
        let (mut master, tty) = pty();
        assert!(is_cooked(&tty));

        let terminal = Terminal::enter_on(&tty, &tty).unwrap();
        assert!(!is_cooked(&tty));
        assert_eq!(read(&mut master, ENTER.len()), ENTER);

        let busy = Terminal::enter_on(&tty, &tty).unwrap_err();
        assert_eq!(busy.kind(), io::ErrorKind::ResourceBusy);
        assert!(!is_cooked(&tty));

        drop(terminal);
        assert!(is_cooked(&tty));
        assert_eq!(read(&mut master, LEAVE.len()), LEAVE);
    }

    #[test]
    fn a_panic_gives_the_terminal_back_once() {
        let _turn = turn();
        let (mut master, mut tty) = pty();
        let terminal = Terminal::enter_on(&tty, &tty).unwrap();
        read(&mut master, ENTER.len());

        assert!(thread::spawn(|| panic!("on purpose")).join().is_err());
        assert!(is_cooked(&tty));
        assert_eq!(read(&mut master, LEAVE.len()), LEAVE);

        // Dropping afterwards writes nothing more.
        drop(terminal);
        tty.write_all(b"end").unwrap();
        assert_eq!(read(&mut master, 3), b"end");
    }

    #[test]
    fn an_unknown_size_is_80_by_24() {
        let _turn = turn();
        let (_master, tty) = pty();
        let terminal = Terminal::enter_on(&tty, &tty).unwrap();
        let set = |cols, rows| {
            let size = Winsize {
                ws_col: cols,
                ws_row: rows,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            tcsetwinsize(&tty, size).unwrap();
            terminal.size().unwrap()
        };
        assert_eq!(set(0, 0), FALLBACK);
        let known = Size {
            cols: 100,
            rows: 30,
        };
        assert_eq!(set(100, 30), known);
    }

    #[test]
    fn a_cell_is_the_window_in_pixels_over_its_cells() {
        let (_master, tty) = pty();
        let cell = |ws_col, ws_row, ws_xpixel, ws_ypixel| {
            let size = Winsize {
                ws_col,
                ws_row,
                ws_xpixel,
                ws_ypixel,
            };
            tcsetwinsize(&tty, size).unwrap();
            let cell = cell_of(&tty);
            (cell.width, cell.height)
        };
        assert_eq!(cell(100, 30, 1005, 600), (10, 20));
        assert_eq!(cell(100, 30, 0, 0), (0, 0));
        assert_eq!(cell(0, 0, 1000, 600), (0, 0));
        let null = File::open("/dev/null").unwrap();
        assert_eq!(cell_of(&null), CellSize::default());
    }

    #[test]
    fn a_file_is_not_a_terminal() {
        let null = File::open("/dev/null").unwrap();
        assert!(Terminal::enter_on(&null, &null).is_err());
    }
}
