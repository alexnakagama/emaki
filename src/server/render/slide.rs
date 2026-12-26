//! The vertical slide between two workspaces: how far it still has to go at a
//! given time, and what the screen shows there. Pure: it is given the time.

use std::time::{Duration, Instant};

use super::Frame;

/// The rows between the arriving workspace and its place, shrinking to 0.
#[derive(Debug, Clone, Copy)]
pub struct Slide {
    from: i32,
    start: Instant,
    duration: Duration,
}

impl Slide {
    /// `None` if there is nothing to slide or no time to do it in.
    pub fn new(from: i32, start: Instant, duration: Duration) -> Option<Slide> {
        (from != 0 && !duration.is_zero()).then_some(Slide {
            from,
            start,
            duration,
        })
    }

    /// The rows still to go at `now`, easing out. `None` once that is 0.
    pub fn offset(&self, now: Instant) -> Option<i32> {
        let elapsed = now.saturating_duration_since(self.start);
        let left = 1.0 - (elapsed.as_secs_f64() / self.duration.as_secs_f64()).min(1.0);
        let offset = (f64::from(self.from) * left.powi(3)).round() as i32;
        (offset != 0).then_some(offset)
    }
}

/// Puts `to` into `into`, `offset` rows below its place, with `from` moving out
/// ahead of it. A negative `offset` puts `to` above. Both frames have the same
/// size. The cursor is hidden; its style and the key and mouse modes are those
/// of `to`.
pub fn blend(from: &Frame, to: &Frame, offset: i32, into: &mut Frame) {
    debug_assert_eq!(from.size, to.size);
    let rows = offset.unsigned_abs().min(u32::from(to.size.rows));
    let moved = rows as usize * usize::from(to.size.cols);
    let kept = to.cells.len() - moved;

    into.size = to.size;
    into.cursor = None;
    into.cursor_style = to.cursor_style;
    into.app_cursor = to.app_cursor;
    into.app_keypad = to.app_keypad;
    into.keyboard = to.keyboard;
    into.mouse = to.mouse;
    into.cells.clear();
    if offset > 0 {
        into.cells.extend_from_slice(&from.cells[kept..]);
        into.cells.extend_from_slice(&to.cells[..kept]);
    } else {
        into.cells.extend_from_slice(&to.cells[moved..]);
        into.cells.extend_from_slice(&from.cells[..moved]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::{Cursor, CursorShape, CursorStyle, Size};

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn nothing_to_slide() {
        let now = Instant::now();
        assert!(Slide::new(0, now, 150 * MS).is_none());
        assert!(Slide::new(40, now, Duration::ZERO).is_none());
    }

    #[test]
    fn shrinks_steadily_to_the_end() {
        let start = Instant::now();
        for from in [40, -40] {
            let slide = Slide::new(from, start, 150 * MS).unwrap();
            assert_eq!(slide.offset(start), Some(from));
            assert_eq!(slide.offset(start + 75 * MS), Some(from / 8));
            let mut last = from.abs();
            for ms in 1..150 {
                let offset = slide.offset(start + ms * MS).unwrap_or(0);
                assert!(offset.abs() <= last && offset.signum() != -from.signum());
                last = offset.abs();
            }
            assert_eq!(slide.offset(start + 150 * MS), None);
            assert_eq!(slide.offset(start + 900 * MS), None);
        }
    }

    /// A frame 2 wide with one row for each letter.
    fn frame(rows: &str) -> Frame {
        let mut frame = Frame::blank(Size {
            cols: 2,
            rows: rows.len() as u16,
        });
        for (cells, c) in frame.cells.chunks_mut(2).zip(rows.chars()) {
            cells.iter_mut().for_each(|cell| cell.ch = c);
        }
        frame
    }

    /// The letters of the blend of `abc` into `xyz`, one for each row.
    fn blended(offset: i32) -> String {
        let mut into = Frame::default();
        blend(&frame("abc"), &frame("xyz"), offset, &mut into);
        assert_eq!(into.size, Size { cols: 2, rows: 3 });
        assert_eq!(into.cells.len(), 6);
        assert!(into.cells.chunks(2).all(|row| row[0] == row[1]));
        into.cells.chunks(2).map(|row| row[0].ch).collect()
    }

    #[test]
    fn arrives_from_below() {
        assert_eq!(blended(3), "abc");
        assert_eq!(blended(2), "bcx");
        assert_eq!(blended(1), "cxy");
        assert_eq!(blended(0), "xyz");
    }

    #[test]
    fn arrives_from_above() {
        assert_eq!(blended(-3), "abc");
        assert_eq!(blended(-2), "zab");
        assert_eq!(blended(-1), "yza");
    }

    #[test]
    fn takes_the_modes_of_the_arriving_side_without_its_cursor() {
        let mut to = frame("xyz");
        to.cursor = Some(Cursor { col: 0, row: 0 });
        (to.app_cursor, to.app_keypad, to.mouse) = (true, true, true);
        to.keyboard = 31;
        to.cursor_style = Some(CursorStyle {
            shape: CursorShape::Bar,
            blinking: false,
        });
        let mut into = Frame::default();
        blend(&frame("abc"), &to, 1, &mut into);
        assert_eq!(into.cursor, None);
        assert!(into.app_cursor && into.app_keypad && into.mouse);
        assert_eq!(into.cursor_style, to.cursor_style);
        assert_eq!(into.keyboard, 31);
    }
}
