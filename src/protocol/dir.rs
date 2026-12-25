//! The directories holding the sessions, which only their user may enter.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::process::getuid;

use crate::protocol::name::Name;

/// Only the owner may read, write or enter.
const MODE: u32 = 0o700;

/// Returns the directory of all sessions, created and secured.
pub fn runtime_dir() -> io::Result<PathBuf> {
    let dir = location(
        std::env::var_os("XDG_RUNTIME_DIR"),
        std::env::var_os("TMPDIR"),
        getuid().as_raw(),
    );
    secure(&dir)?;
    Ok(dir)
}

/// Returns the directory of the session `name`, created and secured.
pub fn session_dir(name: &Name) -> io::Result<PathBuf> {
    let dir = runtime_dir()?.join(name.as_str());
    secure(&dir)?;
    Ok(dir)
}

/// The sessions with a directory in `dir`, sorted. They may have ended.
pub fn sessions(dir: &Path) -> io::Result<Vec<Name>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        // A symlink's type is its own, not its target's.
        if !entry.file_type()?.is_dir() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str().and_then(|n| n.parse().ok()) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// `$XDG_RUNTIME_DIR/emaki`, else `emaki-<uid>` in `$TMPDIR` or `/tmp`.
fn location(runtime: Option<OsString>, tmp: Option<OsString>, uid: u32) -> PathBuf {
    // A relative path would name another place from another directory.
    let absolute = |value: Option<OsString>| value.map(PathBuf::from).filter(|p| p.is_absolute());
    match absolute(runtime) {
        Some(runtime) => runtime.join("emaki"),
        None => absolute(tmp)
            .unwrap_or_else(|| "/tmp".into())
            .join(format!("emaki-{uid}")),
    }
}

/// Creates `dir`, or checks that the one there is a directory of ours, and
/// closes it to others.
fn secure(dir: &Path) -> io::Result<()> {
    let at = |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", dir.display()));
    match DirBuilder::new().mode(MODE).create(dir) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(at(error)),
        _ => {}
    }
    // Not followed: a symlink could lead anywhere.
    let metadata = fs::symlink_metadata(dir).map_err(at)?;
    let refuse = |reason| at(io::Error::new(io::ErrorKind::PermissionDenied, reason));
    if !metadata.is_dir() {
        return Err(refuse("not a directory"));
    }
    if metadata.uid() != getuid().as_raw() {
        return Err(refuse("owned by another user"));
    }
    if metadata.mode() & 0o7777 != MODE {
        fs::set_permissions(dir, Permissions::from_mode(MODE)).map_err(at)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    /// A new empty directory, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("emaki-{name}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().mode() & 0o7777
    }

    #[test]
    fn the_runtime_directory_comes_first() {
        let some = |path: &str| Some(OsString::from(path));
        let at = |runtime, tmp| location(runtime, tmp, 7);
        assert_eq!(at(some("/run/u"), some("/t")), Path::new("/run/u/emaki"));
        assert_eq!(at(None, some("/t")), Path::new("/t/emaki-7"));
        assert_eq!(at(some(""), some("relative")), Path::new("/tmp/emaki-7"));
        assert_eq!(at(None, None), Path::new("/tmp/emaki-7"));
    }

    #[test]
    fn the_directory_is_private() {
        let scratch = Scratch::new("private");
        let dir = scratch.0.join("emaki");
        secure(&dir).unwrap();
        assert_eq!(mode(&dir), MODE);

        fs::set_permissions(&dir, Permissions::from_mode(0o755)).unwrap();
        secure(&dir).unwrap();
        assert_eq!(mode(&dir), MODE);
    }

    #[test]
    fn a_symlink_or_a_file_is_refused() {
        let scratch = Scratch::new("refused");
        let link = scratch.0.join("link");
        symlink(&scratch.0, &link).unwrap();
        let file = scratch.0.join("file");
        fs::write(&file, "").unwrap();
        for path in [link, file] {
            let error = secure(&path).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
        }
    }

    #[test]
    fn only_session_directories_are_listed() {
        let scratch = Scratch::new("sessions");
        for dir in ["work", "main", "ls", "not a name"] {
            fs::create_dir(scratch.0.join(dir)).unwrap();
        }
        fs::write(scratch.0.join("file"), "").unwrap();
        symlink(scratch.0.join("work"), scratch.0.join("link")).unwrap();
        let names = sessions(&scratch.0).unwrap();
        let names: Vec<&str> = names.iter().map(Name::as_str).collect();
        assert_eq!(names, ["main", "work"]);
    }

    #[test]
    fn the_directory_of_another_user_is_refused() {
        // Root owns `/`, so there is nothing to see when we are root.
        if !getuid().is_root() {
            let error = secure(Path::new("/")).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
        }
    }
}
