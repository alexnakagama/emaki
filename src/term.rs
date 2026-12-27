//! A pane's terminal and PTY, expressed in emaki's own types.
//!
//! This is the only module that may import `alacritty_terminal`.

mod cell;
mod colours;
mod cwd;
mod graphics;
mod image;
mod link;
mod listener;
mod pane;
mod pty;
mod screen;
#[cfg(test)]
pub(crate) mod testing;

use std::path::PathBuf;
use std::process::ExitStatus;

pub use colours::{ColourId, Colours, Rgb};
pub use image::{Image, ImageCell, VirtualPlacement, diacritic, diacritic_index};
pub use link::Link;
pub use pane::{PaneInput, spawn};
pub use screen::PaneScreen;

/// Size of a pane's terminal in cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// Size of one cell in pixels; 0 is unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellSize {
    pub width: u16,
    pub height: u16,
}

/// Something a pane reports to its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneEvent {
    /// The screen changed since the last snapshot.
    Dirty,
    /// The program set the title, or reset it with `None`.
    Title(Option<String>),
    /// The bell rang. Sent once until [`PaneInput::heard`].
    Bell,
    /// The pane printed something after [`PaneInput::watch`]. Sent once per call.
    Activity,
    /// Text to put on the clipboard.
    Copy(String),
    /// What the program wants of the mouse changed since the last snapshot.
    Mouse(MouseModes),
    /// The pane is gone. The status is `None` if the child's is unknown.
    Exited(Option<ExitStatus>),
}

/// How to start a pane.
#[derive(Debug, Clone)]
pub struct PaneOptions {
    /// Program and arguments; `None` runs the user's shell.
    pub command: Option<(String, Vec<String>)>,
    /// Working directory; `None` inherits ours.
    pub cwd: Option<PathBuf>,
    /// Variables added to the child's environment.
    pub env: Vec<(String, String)>,
    /// Lines of history kept above the screen.
    pub scrollback: usize,
    pub highlight: Highlight,
}

/// How scroll mode marks text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Highlight {
    /// The text of a search match.
    pub text: Color,
    /// Behind a search match.
    pub background: Color,
    /// Behind the selection; `None` draws it in inverse.
    pub selection: Option<Color>,
}

impl Default for Highlight {
    fn default() -> Self {
        Self {
            text: Color::Indexed(0),
            background: Color::Indexed(3),
            selection: None,
        }
    }
}

/// A copy of the visible screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub size: Size,
    /// Row-major, `size.cols * size.rows` long.
    pub cells: Vec<Cell>,
    /// `None` while the cursor is hidden.
    pub cursor: Option<Cursor>,
    /// The cursor style the program asked for, kept while the cursor is hidden.
    /// `None` is the host terminal's default, and always so while scrolling.
    pub cursor_style: Option<CursorStyle>,
    pub modes: Modes,
    /// `Some` only while scrolling.
    pub scroll: Option<ScrollPosition>,
}

/// A step through a pane's history. While scrolling there is a cursor, and the
/// view follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    /// Starts scrolling without moving.
    Start,
    LineUp,
    LineDown,
    Left,
    Right,
    NextWord,
    PrevWord,
    WordEnd,
    LineStart,
    /// The first character of the line that is not a blank.
    FirstChar,
    LineEnd,
    HalfUp,
    HalfDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
    /// Starts selecting characters at the cursor, or stops if already doing so.
    Select,
    /// The same for whole lines.
    SelectLines,
    /// Copies the selection, if there is one, and returns to live output.
    Copy,
    /// Returns to live output.
    Stop,
    /// Jumps to the next match of the searched text above the cursor, wrapping
    /// around.
    MatchUp,
    /// The same below it.
    MatchDown,
    /// Moves the view and the cursor, upwards if positive.
    Lines(i32),
    /// Starts selecting characters at a cell of the view, dropping any selection.
    SelectFrom {
        col: u16,
        row: u16,
    },
    /// Takes the selection to a cell of the view. One outside is clamped, after
    /// scrolling a line towards a row above or below.
    SelectTo {
        col: i32,
        row: i32,
    },
    /// Copies the selection, if there is one, and clears it without leaving.
    Yank,
}

/// A piece of pasted text, in order: `Start`, any number of `Text`, `End`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paste {
    Start,
    Text(Vec<u8>),
    End,
}

/// Where the view is in the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollPosition {
    /// Lines between the view and the live screen.
    pub offset: usize,
    /// Lines of history.
    pub history: usize,
    /// The last step was a search that matched nothing.
    pub missed: bool,
}

/// Cursor position in cells from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub col: u16,
    pub row: u16,
}

/// How the cursor is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorStyle {
    pub shape: CursorShape,
    pub blinking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

/// Terminal modes that change how input is encoded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modes {
    pub app_cursor: bool,
    pub app_keypad: bool,
    pub bracketed_paste: bool,
    pub focus_events: bool,
    /// The kitty keyboard protocol's flags: 1, 2, 4, 8 and 16.
    pub keyboard: u8,
}

/// Terminal modes that decide what a mouse event does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MouseModes {
    /// The events the program asked to be told of.
    pub reports: Reports,
    /// Reports are encoded as SGR (`?1006`).
    pub sgr: bool,
    /// The wheel is to be sent as arrow keys: on the alternate screen (`?1007`).
    pub wheel_keys: bool,
    /// The form of those arrow keys.
    pub app_cursor: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reports {
    #[default]
    Off,
    /// Presses, releases and the wheel (`?1000`).
    Clicks,
    /// Motion with a button held too (`?1002`, `?1003`).
    Drags,
}

/// One cell of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    /// Combining characters drawn over `ch`.
    pub zerowidth: Option<Box<[char]>>,
    pub fg: Color,
    pub bg: Color,
    pub attrs: Attrs,
    pub width: CellWidth,
    pub link: Option<Link>,
    /// The part of an image shown here, over `bg`. The cell is otherwise blank.
    pub image: Option<ImageCell>,
}

impl Default for Cell {
    /// A blank cell in the default colours.
    fn default() -> Self {
        Self {
            ch: ' ',
            zerowidth: None,
            fg: Color::Default,
            bg: Color::Default,
            attrs: Attrs::default(),
            width: CellWidth::Narrow,
            link: None,
            image: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Color {
    /// The host terminal's foreground or background.
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attrs {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub inverse: bool,
    pub hidden: bool,
    pub strikeout: bool,
    pub underline: Option<Underline>,
    /// `Default` is the colour of the text. Unset without an underline.
    pub underline_color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// How many columns a cell covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CellWidth {
    #[default]
    Narrow,
    /// Covers this column and the next.
    Wide,
    /// The second column of a wide character; draw nothing.
    Spacer,
}

/// The side of a pane that reads and resizes its terminal.
pub trait Screen: Send {
    /// Copies the visible screen into `into`, reusing its buffers.
    fn snapshot(&mut self, into: &mut Snapshot);
    fn resize(&mut self, size: Size);
    /// Moves the view through the history.
    fn scroll(&mut self, scroll: Scroll);
    /// Searches the history for `text` as written, ignoring case unless it has
    /// an uppercase letter, and jumps to the nearest match above the cursor.
    fn search(&mut self, text: &str);
    /// Sets the colours of scroll mode, from the next snapshot on.
    fn set_highlight(&mut self, highlight: Highlight);
}
