//! One client's side of rendering: its size, what it was last sent and what
//! waits to go out with the next frame.

use std::mem;
use std::sync::mpsc::Sender;
use std::time::Instant;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::compose::half;
use super::pacer::Pacer;
use super::upload::Uploads;
use super::{ClientId, Frame, ToClient, diff};
use crate::server::host;
use crate::term::{Cell, CellWidth, Size};

/// Crops or pads `frame` to `size` from the top left. A wide character cut in
/// two becomes a blank, and a cursor left outside is hidden.
pub(super) fn fit(frame: &Frame, size: Size, into: &mut Frame) {
    let cols = usize::from(size.cols);
    into.size = size;
    into.cells.clear();
    into.cells
        .resize(cols * usize::from(size.rows), Cell::default());
    let from = usize::from(frame.size.cols);
    let kept = cols.min(from);
    if kept > 0 {
        let rows = into.cells.chunks_mut(cols).zip(frame.cells.chunks(from));
        for (into, row) in rows {
            into[..kept].clone_from_slice(&row[..kept]);
            // Its other half did not fit.
            if kept < from && into[kept - 1].width == CellWidth::Wide {
                into[kept - 1] = half(&into[kept - 1]);
            }
        }
    }
    into.cursor = frame
        .cursor
        .filter(|cursor| cursor.col < size.cols && cursor.row < size.rows);
    into.cursor_style = frame.cursor_style;
    into.app_cursor = frame.app_cursor;
    into.app_keypad = frame.app_keypad;
    into.keyboard = frame.keyboard;
    into.mouse = frame.mouse;
}

/// A client being sent frames.
pub(super) struct Viewer {
    pub id: ClientId,
    pub sender: Sender<ToClient>,
    /// The size of its terminal.
    pub size: Size,
    pub pacer: Pacer,
    /// The frame its terminal shows.
    pub shown: Option<Frame>,
    /// The buffer for the next one.
    pub spare: Frame,
    /// Whether its terminal shows images.
    pub graphics: bool,
    /// The images its terminal holds.
    pub uploads: Uploads,
    /// Goes out with the next frame.
    pub copied: Option<String>,
    /// Whether a bell goes out with the next frame.
    pub rung: bool,
}

impl Viewer {
    /// A client yet to be sent anything, with its first frame asked for.
    pub fn new(id: ClientId, size: Size, sender: Sender<ToClient>) -> Self {
        let mut pacer = Pacer::default();
        pacer.request();
        Self {
            id,
            sender,
            size,
            pacer,
            shown: None,
            spare: Frame::default(),
            graphics: false,
            uploads: Uploads::default(),
            copied: None,
            rung: false,
        }
    }

    /// Brings the client's terminal up to date with `frame`, sending nothing if
    /// there is nothing new. Returns `false` if the client is gone.
    pub fn send(&mut self, frame: &Frame, now: Instant) -> bool {
        fit(frame, self.size, &mut self.spare);
        let mut bytes = Vec::new();
        // Ahead of the cells that show them.
        let unfinished = if self.graphics {
            self.uploads.prepare(&mut self.spare, &mut bytes)
        } else {
            for cell in &mut self.spare.cells {
                cell.image = None;
            }
            false
        };
        diff(self.shown.as_ref(), &self.spare, &mut bytes);
        if self.shown.is_none() {
            // Asked once; the replies come back as input.
            bytes.extend_from_slice(host::QUERY);
        }
        let previous = self.shown.replace(mem::take(&mut self.spare));
        self.spare = previous.unwrap_or_default();
        if let Some(text) = self.copied.take() {
            // OSC 52: set the clipboard of the client's terminal.
            bytes.extend_from_slice(b"\x1b]52;c;");
            bytes.extend_from_slice(STANDARD.encode(text).as_bytes());
            bytes.push(b'\x07');
        }
        if mem::take(&mut self.rung) {
            bytes.push(b'\x07');
        }
        let sent = !bytes.is_empty();
        self.pacer.drawn(now, sent);
        if unfinished {
            self.pacer.request();
        }
        !sent || self.sender.send(ToClient::Frame(bytes)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{TryRecvError, channel};

    use super::*;
    use crate::term::{Color, Cursor, CursorShape, CursorStyle};

    /// A frame of the given rows, where `漢` takes two columns.
    fn frame(rows: &[&str]) -> Frame {
        let mut cells = Vec::new();
        for ch in rows.iter().flat_map(|row| row.chars()) {
            let cell = Cell {
                ch,
                bg: Color::Indexed(1),
                ..Cell::default()
            };
            if ch == '漢' {
                cells.push(Cell {
                    width: CellWidth::Wide,
                    ..cell.clone()
                });
                cells.push(Cell {
                    ch: ' ',
                    width: CellWidth::Spacer,
                    ..cell
                });
            } else {
                cells.push(cell);
            }
        }
        let size = Size {
            cols: (cells.len() / rows.len()) as u16,
            rows: rows.len() as u16,
        };
        Frame {
            cells,
            ..Frame::blank(size)
        }
    }

    fn fitted(frame: &Frame, cols: u16, rows: u16) -> Frame {
        // Whatever the buffer held before is gone.
        let mut into = self::frame(&["zzzzzzzz"]);
        fit(frame, Size { cols, rows }, &mut into);
        assert_eq!(into.size, Size { cols, rows });
        into
    }

    fn text(frame: &Frame) -> String {
        frame.cells.iter().map(|cell| cell.ch).collect()
    }

    #[test]
    fn crops_from_the_top_left() {
        let got = fitted(&frame(&["abc", "def", "ghi"]), 2, 2);
        assert_eq!(text(&got), "abde");
    }

    #[test]
    fn pads_with_blanks() {
        let got = fitted(&frame(&["ab"]), 3, 2);
        assert_eq!(text(&got), "ab    ");
        assert_eq!(got.cells[2], Cell::default());
        assert_eq!(got.cells[3], Cell::default());
    }

    #[test]
    fn an_empty_size_or_frame_is_fine() {
        assert_eq!(text(&fitted(&frame(&["ab"]), 0, 2)), "");
        assert_eq!(text(&fitted(&Frame::default(), 2, 1)), "  ");
    }

    #[test]
    fn a_cut_wide_character_becomes_a_blank() {
        let wide = frame(&["a漢b", "漢cd"]);
        let got = fitted(&wide, 2, 2);
        assert_eq!(text(&got), "a 漢 ");
        assert_eq!(got.cells[1].width, CellWidth::Narrow);
        assert_eq!(got.cells[1].bg, Color::Indexed(1));
        // A whole one is kept.
        assert_eq!(got.cells[2].width, CellWidth::Wide);
        assert_eq!(got.cells[3].width, CellWidth::Spacer);
    }

    #[test]
    fn a_cursor_outside_is_hidden() {
        let mut full = frame(&["abc", "def"]);
        full.cursor = Some(Cursor { col: 1, row: 1 });
        assert_eq!(fitted(&full, 2, 2).cursor, full.cursor);
        assert_eq!(fitted(&full, 1, 2).cursor, None);
        assert_eq!(fitted(&full, 3, 1).cursor, None);
    }

    #[test]
    fn the_modes_are_kept() {
        let style = Some(CursorStyle {
            shape: CursorShape::Bar,
            blinking: false,
        });
        let full = Frame {
            cursor_style: style,
            app_cursor: true,
            app_keypad: true,
            keyboard: 31,
            mouse: true,
            ..frame(&["ab"])
        };
        let got = fitted(&full, 1, 1);
        assert!(got.app_cursor && got.app_keypad && got.mouse);
        assert_eq!(got.cursor_style, style);
        assert_eq!(got.keyboard, 31);
    }

    fn sent(client: &std::sync::mpsc::Receiver<ToClient>) -> String {
        match client.try_recv() {
            Ok(ToClient::Frame(bytes)) => String::from_utf8(bytes).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn sends_only_what_changed_and_then_waits_for_the_ack() {
        let (sender, client) = channel();
        let mut viewer = Viewer::new(ClientId(1), Size { cols: 2, rows: 1 }, sender);
        let now = Instant::now();
        assert!(viewer.send(&frame(&["abc"]), now));
        let first = sent(&client);
        assert!(first.contains("\x1b[2J") && first.contains("ab") && !first.contains('c'));

        viewer.pacer.request();
        assert_eq!(viewer.pacer.wait(now), None);
        viewer.pacer.acked();
        // The change is out of its sight.
        assert!(viewer.send(&frame(&["abd"]), now));
        assert_eq!(client.try_recv(), Err(TryRecvError::Empty));
        // So no ack is due.
        viewer.pacer.request();
        assert!(viewer.pacer.wait(now).is_some());
    }

    #[test]
    fn a_copy_and_a_bell_follow_the_frame_once() {
        let (sender, client) = channel();
        let mut viewer = Viewer::new(ClientId(1), Size { cols: 2, rows: 1 }, sender);
        viewer.copied = Some("hi".to_string());
        viewer.rung = true;
        let now = Instant::now();
        assert!(viewer.send(&frame(&["ab"]), now));
        assert!(sent(&client).ends_with("\x1b[>q\x1b]52;c;aGk=\x07\x07"));
        assert!(viewer.send(&frame(&["ab"]), now));
        assert_eq!(client.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn the_colours_are_asked_for_with_the_first_frame() {
        let (sender, client) = channel();
        let mut viewer = Viewer::new(ClientId(1), Size { cols: 2, rows: 1 }, sender);
        let query = std::str::from_utf8(host::QUERY).unwrap();
        let now = Instant::now();
        assert!(viewer.send(&frame(&["ab"]), now));
        assert!(sent(&client).ends_with(query));
        assert!(viewer.send(&frame(&["cd"]), now));
        assert!(!sent(&client).contains(query));
    }

    #[test]
    fn says_when_the_client_is_gone() {
        let (sender, client) = channel();
        let mut viewer = Viewer::new(ClientId(1), Size { cols: 2, rows: 1 }, sender);
        drop(client);
        assert!(!viewer.send(&frame(&["ab"]), Instant::now()));
    }
}
