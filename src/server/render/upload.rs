//! The images a client's terminal has been sent, by the kitty graphics
//! protocol. Pure: it only appends the commands.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::sync::{Arc, Weak};

use super::Frame;
use crate::term::{Image, ImageCell};

/// The most data one command carries, as the protocol has it.
const CHUNK: usize = 4096;

/// The most bytes one call appends.
const BUDGET: usize = 1 << 20;

/// More than any one command takes.
const COMMAND: usize = CHUNK + 128;

/// What one terminal holds. Every command is silenced with `q=2`, as a reply
/// would arrive as input.
#[derive(Default)]
pub(super) struct Uploads {
    /// By image id.
    sent: BTreeMap<u32, Sent>,
    /// The image whose chunks are not all out. No other command may come
    /// between them.
    sending: Option<Sending>,
}

struct Sent {
    /// Dead once no pane or frame has the image any more.
    image: Weak<Image>,
    /// The columns and rows of each placement made, by its id.
    placements: HashMap<u32, (u16, u16)>,
}

struct Sending {
    image: Arc<Image>,
    /// The bytes of data already out.
    at: usize,
}

impl Uploads {
    /// Appends what the terminal needs before it can draw `frame`, as far as
    /// the budget goes, and blanks the image cells it is not ready for. Returns
    /// whether there are any, so that another frame should follow.
    pub(super) fn prepare(&mut self, frame: &mut Frame, out: &mut Vec<u8>) -> bool {
        let start = out.len();
        self.advance(out, start);
        if self.sending.is_none() {
            self.delete_gone(out, start);
        }
        let mut waiting = false;
        for cell in &mut frame.cells {
            if let Some(image) = &cell.image
                && !self.ready(image, out, start)
            {
                cell.image = None;
                waiting = true;
            }
        }
        waiting || self.sending.is_some()
    }

    /// Appends what deletes every image sent, and forgets them.
    pub(super) fn clear(&mut self, out: &mut Vec<u8>) {
        // Cut off, the host drops it.
        if self.sending.take().is_some() {
            out.extend_from_slice(b"\x1b_Gm=0,q=2;\x1b\\");
        }
        for &id in self.sent.keys() {
            delete(out, id);
        }
        self.sent.clear();
    }

    /// Whether the terminal can draw this cell, once it has what is appended
    /// here.
    fn ready(&mut self, cell: &ImageCell, out: &mut Vec<u8>, start: usize) -> bool {
        let id = cell.image.id;
        if !self.sent.contains_key(&id) {
            if self.sending.is_some() || !room(out, start) {
                return false;
            }
            self.sent.insert(
                id,
                Sent {
                    image: Arc::downgrade(&cell.image),
                    placements: HashMap::new(),
                },
            );
            self.sending = Some(Sending {
                image: cell.image.clone(),
                at: 0,
            });
            self.advance(out, start);
        }
        let Some(sent) = self.sent.get_mut(&id) else {
            return false;
        };
        // The 24 bits that a placeholder can name.
        let placement = cell.placement.id & 0x00ff_ffff;
        let size = (cell.placement.cols, cell.placement.rows);
        if sent.placements.get(&placement) == Some(&size) {
            return true;
        }
        if self.sending.is_some() || !room(out, start) {
            return false;
        }
        // Without an id a placement is added rather than replaced, so the old
        // ones have to go.
        if placement == 0 && sent.placements.contains_key(&0) {
            // Writing to a `Vec` cannot fail.
            let _ = write!(out, "\x1b_Ga=d,d=i,i={id},q=2\x1b\\");
            sent.placements.clear();
        }
        let _ = write!(out, "\x1b_Ga=p,U=1,i={id}");
        if placement != 0 {
            let _ = write!(out, ",p={placement}");
        }
        let _ = write!(out, ",c={},r={},q=2\x1b\\", size.0, size.1);
        sent.placements.insert(placement, size);
        true
    }

    /// Appends the chunks of the image being sent, as far as the budget goes.
    fn advance(&mut self, out: &mut Vec<u8>, start: usize) {
        let Some(sending) = &mut self.sending else {
            return;
        };
        let image = &sending.image;
        while room(out, start) {
            let end = image.data.len().min(sending.at + CHUNK);
            let more = u8::from(end < image.data.len());
            out.extend_from_slice(b"\x1b_G");
            // Writing to a `Vec` cannot fail.
            if sending.at == 0 {
                let _ = write!(out, "a=t,i={},f={}", image.id, image.format);
                for (key, value) in [("s", image.width), ("v", image.height)] {
                    if value != 0 {
                        let _ = write!(out, ",{key}={value}");
                    }
                }
                if image.zlib {
                    out.extend_from_slice(b",o=z");
                }
                out.push(b',');
            }
            let _ = write!(out, "m={more},q=2;");
            out.extend_from_slice(&image.data[sending.at..end]);
            out.extend_from_slice(b"\x1b\\");
            sending.at = end;
            if more == 0 {
                self.sending = None;
                return;
            }
        }
    }

    /// Deletes the images that are no more, leaving for later those the budget
    /// has no room for.
    fn delete_gone(&mut self, out: &mut Vec<u8>, start: usize) {
        self.sent.retain(|&id, sent| {
            let keep = sent.image.strong_count() > 0 || !room(out, start);
            if !keep {
                delete(out, id);
            }
            keep
        });
    }
}

/// Whether another command fits in what this call may append.
fn room(out: &[u8], start: usize) -> bool {
    out.len() - start + COMMAND <= BUDGET
}

/// Deletes an image, its data and its placements.
fn delete(out: &mut Vec<u8>, id: u32) {
    // Writing to a `Vec` cannot fail.
    let _ = write!(out, "\x1b_Ga=d,d=I,i={id},q=2\x1b\\");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::{Cell, Size, VirtualPlacement};

    fn image(id: u32, data: &[u8]) -> Arc<Image> {
        Arc::new(Image {
            id,
            format: 100,
            width: 0,
            height: 0,
            zlib: false,
            data: data.to_vec(),
        })
    }

    fn cell(image: &Arc<Image>, id: u32, cols: u16) -> Cell {
        Cell {
            image: Some(ImageCell {
                image: image.clone(),
                placement: VirtualPlacement { id, cols, rows: 1 },
                row: 0,
                col: 0,
            }),
            ..Cell::default()
        }
    }

    /// Returns what was appended, whether to go on, and which cells were kept.
    fn prepare(uploads: &mut Uploads, cells: &[Cell]) -> (String, bool, Vec<bool>) {
        let mut frame = Frame::blank(Size {
            cols: cells.len() as u16,
            rows: 1,
        });
        frame.cells.clone_from_slice(cells);
        let mut out = Vec::new();
        let more = uploads.prepare(&mut frame, &mut out);
        let kept = frame
            .cells
            .iter()
            .map(|cell| cell.image.is_some())
            .collect();
        (String::from_utf8(out).unwrap(), more, kept)
    }

    #[test]
    fn an_image_and_its_placement_are_sent_once() {
        let mut uploads = Uploads::default();
        let image = Arc::new(Image {
            id: 7,
            format: 32,
            width: 1,
            height: 2,
            zlib: true,
            data: b"abcd".to_vec(),
        });
        let cells = [cell(&image, 3, 2), cell(&image, 3, 2)];
        let (out, more, kept) = prepare(&mut uploads, &cells);
        assert_eq!(
            out,
            "\x1b_Ga=t,i=7,f=32,s=1,v=2,o=z,m=0,q=2;abcd\x1b\\\
             \x1b_Ga=p,U=1,i=7,p=3,c=2,r=1,q=2\x1b\\"
        );
        assert!(!more);
        assert_eq!(kept, [true, true]);
        assert_eq!(prepare(&mut uploads, &cells).0, "");
    }

    #[test]
    fn a_new_size_places_again() {
        let mut uploads = Uploads::default();
        let image = image(7, b"abcd");
        prepare(&mut uploads, &[cell(&image, 3, 2)]);
        let (out, ..) = prepare(&mut uploads, &[cell(&image, 3, 4)]);
        assert_eq!(out, "\x1b_Ga=p,U=1,i=7,p=3,c=4,r=1,q=2\x1b\\");
        prepare(&mut uploads, &[cell(&image, 0, 2)]);
        let (out, ..) = prepare(&mut uploads, &[cell(&image, 0, 4)]);
        assert_eq!(
            out,
            "\x1b_Ga=d,d=i,i=7,q=2\x1b\\\x1b_Ga=p,U=1,i=7,c=4,r=1,q=2\x1b\\"
        );
    }

    #[test]
    fn a_large_image_takes_several_calls_and_holds_back_the_rest() {
        let mut uploads = Uploads::default();
        let large = image(1, &vec![b'a'; 2 * BUDGET]);
        let small = image(2, b"abcd");
        let cells = [cell(&large, 0, 1), cell(&small, 0, 1)];
        let mut all = String::new();
        let mut calls = 0;
        loop {
            let (out, more, kept) = prepare(&mut uploads, &cells);
            assert!(out.len() <= BUDGET);
            all += &out;
            calls += 1;
            if !more {
                assert_eq!(kept, [true, true]);
                break;
            }
            assert_eq!(kept, [false, false]);
        }
        assert_eq!(calls, 3);
        let chunks: Vec<_> = all.split_terminator("\x1b\\").collect();
        assert!(chunks[0].starts_with("\x1b_Ga=t,i=1,f=100,m=1,q=2;aaaa"));
        assert!(chunks[1].starts_with("\x1b_Gm=1,q=2;aaaa"));
        // The other image comes only after the last chunk.
        let count = 2 * BUDGET / CHUNK;
        assert!(chunks[count - 1].starts_with("\x1b_Gm=0,q=2;"));
        assert_eq!(chunks[count], "\x1b_Ga=p,U=1,i=1,c=1,r=1,q=2");
        assert!(chunks[count + 1].starts_with("\x1b_Ga=t,i=2,"));
        let data: usize = chunks[..count]
            .iter()
            .map(|chunk| chunk.split_once(';').unwrap().1.len())
            .sum();
        assert_eq!(data, 2 * BUDGET);
    }

    #[test]
    fn an_image_that_is_gone_is_deleted() {
        let mut uploads = Uploads::default();
        let image = image(7, b"abcd");
        prepare(&mut uploads, &[cell(&image, 0, 1)]);
        // Kept while something has it, shown or not.
        assert_eq!(prepare(&mut uploads, &[]).0, "");
        drop(image);
        let (out, ..) = prepare(&mut uploads, &[]);
        assert_eq!(out, "\x1b_Ga=d,d=I,i=7,q=2\x1b\\");
        assert_eq!(prepare(&mut uploads, &[]).0, "");
    }

    #[test]
    fn clear_cuts_off_and_deletes_everything() {
        let mut uploads = Uploads::default();
        let small = image(1, b"abcd");
        let large = image(2, &vec![b'a'; 2 * BUDGET]);
        prepare(&mut uploads, &[cell(&small, 0, 1), cell(&large, 0, 1)]);
        let mut out = Vec::new();
        uploads.clear(&mut out);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\x1b_Gm=0,q=2;\x1b\\\x1b_Ga=d,d=I,i=1,q=2\x1b\\\x1b_Ga=d,d=I,i=2,q=2\x1b\\"
        );
        let (out, ..) = prepare(&mut uploads, &[cell(&small, 0, 1)]);
        assert!(out.starts_with("\x1b_Ga=t,i=1,"));
    }
}
