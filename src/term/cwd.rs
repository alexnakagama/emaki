//! The directory a pane's program is in, asked of the system by process id.

use std::path::PathBuf;

/// The directory of the foreground process group of `pid`'s terminal, or that
/// of `pid` itself if there is no such group or it cannot be read. `None` if
/// neither can be.
pub(super) fn of(pid: u32) -> Option<PathBuf> {
    foreground(pid).and_then(cwd).or_else(|| cwd(pid))
}

/// The foreground process group of `pid`'s controlling terminal, which is also
/// the process id of the group's leader.
fn foreground(pid: u32) -> Option<u32> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        // The program's name is in parentheses and may hold anything, so the
        // fields are counted from the last `)`.
        let name_end = stat.iter().rposition(|&byte| byte == b')')?;
        let fields = std::str::from_utf8(&stat[name_end + 1..]).ok()?;
        let tpgid: i32 = fields.split_ascii_whitespace().nth(5)?.parse().ok()?;
        u32::try_from(tpgid).ok().filter(|&group| group > 0)
    }
    #[cfg(target_os = "macos")]
    {
        let info: libc::proc_bsdinfo = pid_info(pid, libc::PROC_PIDTBSDINFO)?;
        Some(info.e_tpgid).filter(|&group| group > 0)
    }
}

/// The working directory of a process.
fn cwd(pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStringExt;

        let info: libc::proc_vnodepathinfo = pid_info(pid, libc::PROC_PIDVNODEPATHINFO)?;
        // One array of `MAXPATHLEN`, which `libc` declares in pieces.
        let path: Vec<u8> = info
            .pvi_cdir
            .vip_path
            .as_flattened()
            .iter()
            .map(|&byte| byte as u8)
            .take_while(|&byte| byte != 0)
            .collect();
        (!path.is_empty()).then(|| std::ffi::OsString::from_vec(path).into())
    }
}

/// One of the structures the system keeps about a process. `T` must be the one
/// that `flavor` names, and valid when zeroed.
#[cfg(target_os = "macos")]
fn pid_info<T>(pid: u32, flavor: libc::c_int) -> Option<T> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let size = libc::c_int::try_from(size_of::<T>()).ok()?;
    let mut info = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: `info` is writable for the `size` bytes that are passed.
    let written = unsafe { libc::proc_pidinfo(pid, flavor, 0, info.as_mut_ptr().cast(), size) };
    // SAFETY: it started zeroed, which the caller says is a valid `T`, and a
    // full return means the system then filled it.
    (written == size).then(|| unsafe { info.assume_init() })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use alacritty_terminal::event::WindowSize;
    use alacritty_terminal::tty::{self, Options, Pty, Shell};

    use super::*;

    /// Runs a shell that leads a terminal of its own, as a pane's child does.
    /// Without one it would report the terminal the tests were started from.
    fn start(program: &str, directory: &Path) -> Pty {
        let options = Options {
            shell: Some(Shell::new(
                program.into(),
                vec!["-c".into(), "sleep 60; true".into()],
            )),
            working_directory: Some(directory.to_owned()),
            ..Options::default()
        };
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 0,
            cell_height: 0,
        };
        tty::new(&options, size, 0).unwrap()
    }

    #[test]
    fn a_child_is_found_where_it_was_started() {
        let directory = fs::canonicalize("/usr").unwrap();
        let pty = start("/bin/sh", &directory);
        let pid = pty.child().id();
        assert_eq!(foreground(pid), Some(pid));
        assert_eq!(of(pid), Some(directory));
    }

    #[test]
    fn a_program_name_may_hold_a_parenthesis() {
        let directory = std::env::temp_dir().join(format!("emaki-cwd-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let program = directory.join("a) b");
        std::os::unix::fs::symlink("/bin/sh", &program).unwrap();
        let pty = start(program.to_str().unwrap(), &directory);
        let pid = pty.child().id();

        let found = (foreground(pid), of(pid));
        drop(pty);
        let wanted = (Some(pid), Some(fs::canonicalize(&directory).unwrap()));
        fs::remove_dir_all(&directory).unwrap();
        assert_eq!(found, wanted);
    }

    #[test]
    fn an_unused_pid_has_no_directory() {
        // Above the largest pid either system hands out.
        assert_eq!(of(u32::MAX), None);
    }
}
