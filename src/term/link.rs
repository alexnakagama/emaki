//! A hyperlink set with OSC 8.

use alacritty_terminal::term::cell::Hyperlink;

/// Where a cell links to. A copy shares the text of the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link(Hyperlink);

impl Link {
    pub(super) fn from_backend(link: Hyperlink) -> Self {
        Self(link)
    }

    /// The id the program gave, or one made up for it. Cells of one link share it.
    pub fn id(&self) -> &str {
        self.0.id()
    }

    pub fn uri(&self) -> &str {
        self.0.uri()
    }

    #[cfg(test)]
    pub(crate) fn new(id: &str, uri: &str) -> Self {
        Self(Hyperlink::new(Some(id), uri.to_owned()))
    }
}
