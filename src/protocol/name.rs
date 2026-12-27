//! The name of a session.

use std::fmt;
use std::str::FromStr;

/// The longest name. It keeps the socket's path within what macOS takes.
const MAX_LEN: usize = 32;

/// Names that would be taken for a command.
const RESERVED: [&str; 4] = ["ls", "kill", "run", "server"];

/// A session's name: safe as a path component and as an argument.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name(String);

impl Name {
    /// The session meant when none is named.
    const DEFAULT: &str = "main";

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_default(&self) -> bool {
        self.0 == Self::DEFAULT
    }
}

impl Default for Name {
    fn default() -> Self {
        Self(Self::DEFAULT.into())
    }
}

impl FromStr for Name {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
        let reason = if name.is_empty() || name.len() > MAX_LEN {
            "it must have 1 to 32 characters"
        } else if !name.bytes().all(allowed) {
            "only letters, digits, `_` and `-` are allowed"
        } else if name.starts_with('-') {
            "it can't start with `-`"
        } else if RESERVED.contains(&name) {
            "it is a command"
        } else {
            return Ok(Self(name.into()));
        };
        Err(format!("invalid session name {name:?}: {reason}"))
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_names_are_kept() {
        let longest = "a".repeat(MAX_LEN);
        for name in ["main", "a", "Work_2-b", "_", "lsx", longest.as_str()] {
            let parsed: Name = name.parse().unwrap();
            assert_eq!(parsed.as_str(), name);
            assert_eq!(parsed.to_string(), name);
        }
    }

    #[test]
    fn invalid_names_are_refused() {
        let long = "a".repeat(MAX_LEN + 1);
        let names = [
            "",
            "-a",
            "--version",
            "a b",
            "a/b",
            ".",
            "..",
            "é",
            "ls",
            "kill",
            "run",
            "server",
        ];
        for name in names.into_iter().chain([long.as_str()]) {
            assert!(name.parse::<Name>().is_err(), "{name:?}");
        }
    }

    #[test]
    fn only_main_is_the_default() {
        assert!(Name::default().is_default());
        assert_eq!("main".parse(), Ok(Name::default()));
        assert!(!"work".parse::<Name>().unwrap().is_default());
    }
}
