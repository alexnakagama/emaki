//! A host terminal for tests: feeds bytes to an emulator and reads its screen.

use std::sync::Arc;

use alacritty_terminal::vte::ansi::Processor;

use super::listener::Listener;
use super::{Highlight, PaneScreen, Screen, Size, Snapshot};

pub(crate) struct Host {
    screen: PaneScreen,
    parser: Processor,
}

impl Host {
    pub(crate) fn new(size: Size) -> Self {
        let listener = Listener::new(Arc::new(|_| {}));
        Self {
            screen: PaneScreen::new(size, 0, Highlight::default(), listener),
            parser: Processor::new(),
        }
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut *self.screen.term().lock(), bytes);
    }

    pub(crate) fn snapshot(&mut self) -> Snapshot {
        let mut snapshot = Snapshot::default();
        self.screen.snapshot(&mut snapshot);
        snapshot
    }
}
