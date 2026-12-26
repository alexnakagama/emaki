//! The colours of everything emaki draws around the panes.

use crate::term::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// Marks what has the focus.
    pub accent: Color,
    /// Text on an `accent` background.
    pub on_accent: Color,
    pub separator: Color,
    /// Inactive names in the status bar.
    pub muted: Color,
    pub bar_text: Color,
    /// A pane or workspace that rang the bell, in the status bar.
    pub alert: Color,
    pub bar_background: Color,
}

impl Default for Theme {
    /// The terminal's own palette, with the bar left unfilled.
    fn default() -> Self {
        Theme {
            accent: Color::Indexed(2),
            on_accent: Color::Indexed(0),
            separator: Color::Indexed(8),
            muted: Color::Indexed(8),
            bar_text: Color::Default,
            alert: Color::Indexed(3),
            bar_background: Color::Default,
        }
    }
}
