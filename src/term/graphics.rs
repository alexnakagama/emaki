//! A pane's images: the graphics commands of its program, the filter that
//! takes them out of its output, and what they keep. Only direct
//! transmissions and virtual placements are supported.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use rustix::io::Errno;

use super::{Image, VirtualPlacement};

/// The most bytes of image data a pane keeps.
const QUOTA: usize = 64 << 20;

/// The most images a pane keeps, so that tiny ones cannot pile up.
const IMAGES: usize = 4096;

/// The most virtual placements of one image.
const PLACEMENTS: usize = 64;

/// The most bytes of one command that are kept: enough to tell that its data is
/// over the quota.
const COMMAND: usize = QUOTA + 4096;

const ESC: u8 = 0x1b;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;

/// A pane's images, shared by its thread and its screen. Never held while
/// taking the terminal lock.
pub(super) type SharedImages = Arc<Mutex<Images>>;

/// How much of a command the filter has seen.
#[derive(Default)]
enum State {
    #[default]
    Ground,
    /// `ESC`.
    Escape,
    /// `ESC _`.
    Apc,
    /// `ESC _ G` and what followed.
    Body(Vec<u8>),
    /// An `ESC` in the body.
    End(Vec<u8>),
}

/// The callback for a command, given what lies between `ESC _ G` and `ST`.
pub(super) type OnCommand = Box<dyn FnMut(&[u8]) + Send>;

/// Takes the graphics commands out of what it reads and passes every other
/// byte on unchanged.
pub(super) struct Filter<R> {
    inner: R,
    on_command: OnCommand,
    state: State,
    /// Bytes to pass on, of which `taken` have been.
    out: Vec<u8>,
    taken: usize,
}

impl<R: Read> Filter<R> {
    pub(super) fn new(inner: R, on_command: OnCommand) -> Self {
        Self {
            inner,
            on_command,
            state: State::Ground,
            out: Vec::new(),
            taken: 0,
        }
    }

    fn filter(&mut self, input: &[u8]) {
        let mut at = 0;
        while let Some(&byte) = input.get(at) {
            // Cleared by a byte that only ends what was held.
            let mut consumed = true;
            self.state = match std::mem::take(&mut self.state) {
                State::Ground if byte == ESC => State::Escape,
                State::Ground => {
                    self.out.push(byte);
                    State::Ground
                }
                State::Escape if byte == b'_' => State::Apc,
                State::Escape => {
                    self.out.push(ESC);
                    consumed = false;
                    State::Ground
                }
                State::Apc if byte == b'G' => State::Body(Vec::new()),
                State::Apc => {
                    self.out.extend_from_slice(&[ESC, b'_']);
                    consumed = false;
                    State::Ground
                }
                State::Body(body) if byte == ESC => State::End(body),
                // These cancel a command, as they do in the backend.
                State::Body(_) if byte == CAN || byte == SUB => {
                    self.out.push(byte);
                    State::Ground
                }
                State::Body(mut body) => {
                    // The rest of the body is copied at once.
                    let rest = &input[at..];
                    let len = rest
                        .iter()
                        .position(|&byte| matches!(byte, ESC | CAN | SUB))
                        .unwrap_or(rest.len());
                    let room = COMMAND.saturating_sub(body.len());
                    body.extend_from_slice(&rest[..len.min(room)]);
                    at += len - 1;
                    State::Body(body)
                }
                State::End(body) if byte == b'\\' => {
                    (self.on_command)(&body);
                    State::Ground
                }
                // Another sequence cut the command off.
                State::End(_) => {
                    consumed = false;
                    State::Escape
                }
            };
            at += usize::from(consumed);
        }
    }

    /// Passes on what was held for a command that never came.
    fn finish(&mut self) {
        match std::mem::take(&mut self.state) {
            State::Escape => self.out.push(ESC),
            State::Apc => self.out.extend_from_slice(&[ESC, b'_']),
            State::Ground | State::Body(_) | State::End(_) => {}
        }
    }

    /// Moves what waits to be passed on into `buf`.
    fn pass_on(&mut self, buf: &mut [u8]) -> usize {
        let waiting = &self.out[self.taken..];
        let len = waiting.len().min(buf.len());
        buf[..len].copy_from_slice(&waiting[..len]);
        self.taken += len;
        if self.taken == self.out.len() {
            self.out.clear();
            self.taken = 0;
        }
        len
    }
}

impl<R: Read> Read for Filter<R> {
    /// Fails with `Interrupted` when a read held only commands, as 0 would
    /// mean the end.
    ///
    /// Gives 0 for `EIO`, which Linux answers once the program has gone. The
    /// event loop drops bytes not yet parsed on an error, and not on 0.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if !self.out.is_empty() {
            return Ok(self.pass_on(buf));
        }
        let len = match self.inner.read(buf) {
            Err(error) if error.raw_os_error() == Some(Errno::IO.raw_os_error()) => 0,
            read => read?,
        };
        // Most output has no escape at all, and stays where it is.
        if matches!(self.state, State::Ground) && !buf[..len].contains(&ESC) {
            return Ok(len);
        }
        if len == 0 {
            self.finish();
        } else {
            self.filter(&buf[..len]);
        }
        match self.pass_on(buf) {
            0 if len != 0 => Err(io::ErrorKind::Interrupted.into()),
            passed => Ok(passed),
        }
    }
}

/// The keys of a command. Those absent are 0, or `None`.
#[derive(Debug, Clone, Copy, Default)]
struct Keys {
    a: Option<u8>,
    t: Option<u8>,
    o: Option<u8>,
    d: Option<u8>,
    e: Option<u8>,
    f: u32,
    i: u32,
    number: u32,
    p: u32,
    q: Option<u32>,
    m: u32,
    s: u32,
    v: u32,
    c: u32,
    r: u32,
    unicode: u32,
    /// Whether any key but `m` and `q` is present, as no later chunk has one.
    opens: bool,
    malformed: bool,
}

impl Keys {
    fn parse(control: &[u8]) -> Self {
        let mut keys = Self::default();
        for pair in control.split(|&byte| byte == b',') {
            if pair.is_empty() {
                continue;
            }
            let &[key, b'=', ref value @ ..] = pair else {
                keys.malformed = true;
                continue;
            };
            keys.opens |= !matches!(key, b'm' | b'q');
            let letter = match value {
                &[letter] => Some(letter),
                _ => None,
            };
            let number = std::str::from_utf8(value)
                .ok()
                .and_then(|value| value.parse::<u32>().ok());
            let slot = match key {
                b'a' | b't' | b'o' | b'd' | b'e' => {
                    let slot = match key {
                        b'a' => &mut keys.a,
                        b't' => &mut keys.t,
                        b'o' => &mut keys.o,
                        b'd' => &mut keys.d,
                        _ => &mut keys.e,
                    };
                    *slot = letter;
                    keys.malformed |= letter.is_none();
                    continue;
                }
                b'q' => {
                    keys.q = number;
                    keys.malformed |= number.is_none();
                    continue;
                }
                b'f' => &mut keys.f,
                b'i' => &mut keys.i,
                b'I' => &mut keys.number,
                b'p' => &mut keys.p,
                b'm' => &mut keys.m,
                b's' => &mut keys.s,
                b'v' => &mut keys.v,
                b'c' => &mut keys.c,
                b'r' => &mut keys.r,
                b'U' => &mut keys.unicode,
                // Keys of what is not supported.
                _ => continue,
            };
            match number {
                Some(number) => *slot = number,
                None => keys.malformed = true,
            }
        }
        keys
    }

    fn action(&self) -> u8 {
        self.a.unwrap_or(b't')
    }

    /// The reply to this command, unless it has no id or silences it.
    fn reply(&self, result: Result<(), &str>, supported: bool) -> Option<String> {
        let silenced = match result {
            Ok(()) => 1,
            Err(_) => 2,
        };
        if !supported || self.q.unwrap_or(0) >= silenced || (self.i == 0 && self.number == 0) {
            return None;
        }
        let mut keys = Vec::new();
        for (key, value) in [("i", self.i), ("I", self.number), ("p", self.p)] {
            if value != 0 {
                keys.push(format!("{key}={value}"));
            }
        }
        let message = result.err().unwrap_or("OK");
        Some(format!("\x1b_G{};{message}\x1b\\", keys.join(",")))
    }

    /// The reply to a feature query: the keys asked about that are supported.
    fn features(&self, action: u8, supported: bool) -> Option<String> {
        if !supported || self.i == 0 || self.q.unwrap_or(0) >= 1 {
            return None;
        }
        let mut reply = format!("\x1b_Gi={}", self.i);
        if matches!(action, b't' | b'T' | b'p' | b'd' | b'q') {
            reply += &format!(",e={}", char::from(action));
            let sends = matches!(action, b't' | b'T' | b'q');
            if sends && matches!(self.f, 24 | 100) {
                reply += &format!(",f={}", self.f);
            }
            if sends && self.o == Some(b'z') {
                reply += ",o=z";
            }
            if matches!(action, b'T' | b'p') {
                for (key, value) in [("U", self.unicode.min(1)), ("c", self.c), ("r", self.r)] {
                    if value != 0 {
                        reply += &format!(",{key}={value}");
                    }
                }
            }
            if action == b'd' && matches!(self.d, Some(b'i' | b'I')) {
                reply += &format!(",d={}", self.d.map(char::from).unwrap_or('i'));
            }
        }
        Some(reply + ";OK\x1b\\")
    }

    /// Whether the data can be kept, going by the keys.
    fn check_transmission(&self) -> Result<(), &'static str> {
        if self.number != 0 {
            return Err("EINVAL:image numbers are not supported");
        }
        if self.t.unwrap_or(b'd') != b'd' {
            return Err("EINVAL:only direct transmission is supported");
        }
        if !matches!(self.o, None | Some(b'z')) {
            return Err("EINVAL:unknown compression");
        }
        match self.f {
            0 | 24 | 32 if self.s == 0 || self.v == 0 => Err("EINVAL:no size"),
            0 | 24 | 32 | 100 => Ok(()),
            _ => Err("EINVAL:unknown format"),
        }
    }

    /// The virtual placement the keys ask for.
    fn placement(&self) -> Result<VirtualPlacement, &'static str> {
        if self.unicode != 1 {
            return Err("EINVAL:only virtual placements are supported");
        }
        match (u16::try_from(self.c), u16::try_from(self.r)) {
            (Ok(cols @ 1..), Ok(rows @ 1..)) => Ok(VirtualPlacement {
                id: self.p,
                cols,
                rows,
            }),
            _ => Err("EINVAL:bad number of columns or rows"),
        }
    }
}

/// Data is passed on to other terminals, so nothing else may be in it.
fn is_base64(data: &[u8]) -> bool {
    let padding = data.iter().rev().take_while(|&&byte| byte == b'=').count();
    let text = &data[..data.len() - padding];
    padding <= 2
        && !text.is_empty()
        && text
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
}

/// An id no other transmission has, until 2^24 of them.
fn unique_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed) % 0x00ff_ffff + 1
}

/// A transmission whose last chunk has not come.
struct Transmission {
    keys: Keys,
    data: Vec<u8>,
    too_big: bool,
}

struct Entry {
    /// The id the program gave.
    id: u32,
    image: Arc<Image>,
    placements: Vec<VirtualPlacement>,
}

impl Entry {
    fn place(&mut self, placement: VirtualPlacement) {
        self.placements.retain(|old| old.id != placement.id);
        if self.placements.len() == PLACEMENTS {
            self.placements.remove(0);
        }
        self.placements.push(placement);
    }
}

/// The images of one pane, oldest first.
#[derive(Default)]
pub(super) struct Images {
    entries: VecDeque<Entry>,
    /// The bytes of data in `entries`.
    bytes: usize,
    pending: Option<Transmission>,
}

impl Images {
    /// Acts on a command, `body` being what lies between `ESC _ G` and `ST`,
    /// and returns the reply. There is none unless images are `supported`.
    pub(super) fn command(&mut self, body: &[u8], supported: bool) -> Option<String> {
        let (control, payload) = match body.iter().position(|&byte| byte == b';') {
            Some(at) => (&body[..at], &body[at + 1..]),
            None => (body, &[][..]),
        };
        let keys = Keys::parse(control);
        if !keys.opens
            && let Some(mut pending) = self.pending.take()
        {
            pending.keys.q = keys.q.or(pending.keys.q);
            pending.keys.m = keys.m;
            return self.receive(pending, payload, supported);
        }
        if keys.malformed {
            self.pending = None;
            return keys.reply(Err("EINVAL:malformed command"), supported);
        }
        match keys.action() {
            // A query leaves a transmission in progress alone.
            b'q' => match keys.e {
                Some(action) => keys.features(action, supported),
                None => {
                    let result = keys
                        .check_transmission()
                        .and_then(|()| is_base64(payload).then_some(()).ok_or("EINVAL:bad data"));
                    keys.reply(result, supported)
                }
            },
            b't' | b'T' => {
                let transmission = Transmission {
                    keys,
                    data: Vec::new(),
                    too_big: false,
                };
                self.pending = None;
                self.receive(transmission, payload, supported)
            }
            b'p' => {
                self.pending = None;
                let result = self.put(&keys);
                keys.reply(result, supported)
            }
            b'd' => {
                self.pending = None;
                match self.delete(&keys) {
                    Ok(()) => None,
                    Err(error) => keys.reply(Err(error), supported),
                }
            }
            _ => {
                self.pending = None;
                keys.reply(Err("EINVAL:unsupported action"), supported)
            }
        }
    }

    /// The image the program calls `id`, and its placement called `placement`,
    /// or any if that is 0.
    pub(super) fn get(&self, id: u32, placement: u32) -> Option<(Arc<Image>, VirtualPlacement)> {
        let entry = self.entries.iter().find(|entry| entry.id == id)?;
        let found = entry
            .placements
            .iter()
            .find(|known| placement == 0 || known.id == placement)?;
        Some((entry.image.clone(), *found))
    }

    /// Takes a chunk, and keeps the image if it is the last.
    fn receive(
        &mut self,
        mut transmission: Transmission,
        chunk: &[u8],
        supported: bool,
    ) -> Option<String> {
        transmission.too_big |= transmission.data.len() + chunk.len() > QUOTA;
        if transmission.too_big {
            transmission.data = Vec::new();
        } else {
            transmission.data.extend_from_slice(chunk);
        }
        if transmission.keys.m == 1 {
            self.pending = Some(transmission);
            return None;
        }
        let keys = transmission.keys;
        let result = self.keep(transmission);
        keys.reply(result, supported)
    }

    fn keep(&mut self, transmission: Transmission) -> Result<(), &'static str> {
        let Transmission {
            keys,
            mut data,
            too_big,
        } = transmission;
        keys.check_transmission()?;
        if too_big {
            return Err("EFBIG:image too large");
        }
        if !is_base64(&data) {
            return Err("EINVAL:bad data");
        }
        let placement = match keys.action() {
            b'T' => Some(keys.placement()?),
            _ => None,
        };
        // No placeholder can name an image without an id.
        if keys.i == 0 {
            return Ok(());
        }
        self.remove(keys.i);
        data.shrink_to_fit();
        self.bytes += data.len();
        self.entries.push_back(Entry {
            id: keys.i,
            image: Arc::new(Image {
                id: unique_id(),
                format: match keys.f {
                    24 => 24,
                    100 => 100,
                    _ => 32,
                },
                width: keys.s,
                height: keys.v,
                zlib: keys.o.is_some(),
                data,
            }),
            placements: placement.into_iter().collect(),
        });
        while self.bytes > QUOTA || self.entries.len() > IMAGES {
            let Some(oldest) = self.entries.pop_front() else {
                break;
            };
            self.bytes -= oldest.image.data.len();
        }
        Ok(())
    }

    fn put(&mut self, keys: &Keys) -> Result<(), &'static str> {
        if keys.number != 0 {
            return Err("EINVAL:image numbers are not supported");
        }
        let placement = keys.placement()?;
        let entry = self.entries.iter_mut().find(|entry| entry.id == keys.i);
        entry.ok_or("ENOENT:no such image")?.place(placement);
        Ok(())
    }

    fn delete(&mut self, keys: &Keys) -> Result<(), &'static str> {
        if keys.number != 0 {
            return Err("EINVAL:image numbers are not supported");
        }
        let what = keys.d.unwrap_or(b'a');
        match what {
            b'i' | b'I' => {
                let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == keys.i) else {
                    return Ok(());
                };
                entry
                    .placements
                    .retain(|placement| keys.p != 0 && placement.id != keys.p);
                if what == b'I' && entry.placements.is_empty() {
                    self.remove(keys.i);
                }
                Ok(())
            }
            // These are about where classic placements are on the screen, and
            // never touch virtual ones.
            b'a' | b'A' | b'c' | b'C' | b'p' | b'P' | b'q' | b'Q' => Ok(()),
            b'x' | b'X' | b'y' | b'Y' | b'z' | b'Z' => Ok(()),
            _ => Err("EINVAL:unsupported delete"),
        }
    }

    fn remove(&mut self, id: u32) {
        if let Some(at) = self.entries.iter().position(|entry| entry.id == id)
            && let Some(entry) = self.entries.remove(at)
        {
            self.bytes -= entry.image.data.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives one of `chunks` for each read.
    struct Chunks(VecDeque<Vec<u8>>);

    impl Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let Some(chunk) = self.0.pop_front() else {
                return Ok(0);
            };
            buf[..chunk.len()].copy_from_slice(&chunk);
            Ok(chunk.len())
        }
    }

    /// The bytes passed on and the commands seen.
    fn filtered(chunks: &[&[u8]]) -> (Vec<u8>, Vec<Vec<u8>>) {
        let chunks = chunks.iter().map(|chunk| chunk.to_vec()).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        let on_command = Box::new(move |body: &[u8]| tx.send(body.to_vec()).unwrap());
        let mut filter = Filter::new(Chunks(chunks), on_command);
        let (mut passed, mut buf) = (Vec::new(), [0; 64]);
        loop {
            match filter.read(&mut buf) {
                Ok(0) => break,
                Ok(len) => passed.extend_from_slice(&buf[..len]),
                Err(error) => assert_eq!(error.kind(), io::ErrorKind::Interrupted),
            }
        }
        (passed, rx.try_iter().collect())
    }

    #[test]
    fn a_command_cut_at_any_byte_gives_the_same_result() {
        let input = b"a\x1b_Gi=1;AAAA\x1b\\b\x1b[0m\x1b_x\x1b\\\x1b\x1b_Gm=0\x1b\\c";
        let passed = b"a" as &[u8];
        let passed = [passed, b"b\x1b[0m\x1b_x\x1b\\\x1bc"].concat();
        let commands = vec![b"i=1;AAAA".to_vec(), b"m=0".to_vec()];
        let wanted = (passed, commands);
        for cut in 1..input.len() {
            let (first, second) = input.split_at(cut);
            assert_eq!(filtered(&[first, second]), wanted, "cut at {cut}");
        }
        let bytes: Vec<&[u8]> = input.chunks(1).collect();
        assert_eq!(filtered(&bytes), wanted);
    }

    #[test]
    fn a_command_that_is_cut_off_is_dropped() {
        for (input, wanted) in [
            (&b"\x1b_Gi=1\x1b[0mx"[..], &b"\x1b[0mx"[..]),
            (b"\x1b_Gi=1\x18x", b"\x18x"),
            (b"\x1b_Gi=1\x1b\x1b\\", b"\x1b\x1b\\"),
            (b"x\x1b_", b"x\x1b_"),
            (b"x\x1b", b"x\x1b"),
        ] {
            assert_eq!(filtered(&[input]), (wanted.to_vec(), vec![]), "{input:?}");
        }
    }

    fn run(images: &mut Images, body: &str) -> Option<String> {
        images.command(body.as_bytes(), true)
    }

    fn reply(text: &str) -> Option<String> {
        Some(format!("\x1b_G{text}\x1b\\"))
    }

    #[test]
    fn a_transmission_with_a_placement_is_found() {
        let mut images = Images::default();
        let ok = run(&mut images, "a=T,U=1,i=7,f=100,c=4,r=2;AAAA");
        assert_eq!(ok, reply("i=7;OK"));
        let (image, placement) = images.get(7, 0).expect("kept");
        assert_eq!((image.format, image.zlib), (100, false));
        assert_eq!(image.data, b"AAAA");
        assert_eq!((placement.cols, placement.rows), (4, 2));
        assert!(images.get(8, 0).is_none());
        assert!(images.get(7, 1).is_none());
    }

    #[test]
    fn a_placement_can_come_later() {
        let mut images = Images::default();
        let missing = run(&mut images, "a=p,U=1,i=7,c=1,r=1");
        assert_eq!(missing, reply("i=7;ENOENT:no such image"));
        run(&mut images, "i=7,f=24,s=1,v=1,o=z;AAAA");
        assert!(images.get(7, 0).is_none());
        let ok = run(&mut images, "a=p,U=1,i=7,p=3,c=1,r=1");
        assert_eq!(ok, reply("i=7,p=3;OK"));
        let (image, placement) = images.get(7, 3).expect("placed");
        assert_eq!((image.width, image.height, image.zlib), (1, 1, true));
        assert_eq!(placement.id, 3);
        assert!(images.get(7, 0).is_some());
    }

    #[test]
    fn chunks_are_joined_and_answered_once() {
        let mut images = Images::default();
        assert_eq!(run(&mut images, "a=T,U=1,i=1,f=100,c=1,r=1,m=1;AAAA"), None);
        assert_eq!(run(&mut images, "m=1;BBBB"), None);
        let query = run(&mut images, "a=q,i=2,e=T,U=1");
        assert_eq!(query, reply("i=2,e=T,U=1;OK"));
        assert_eq!(run(&mut images, "m=0;CC=="), reply("i=1;OK"));
        assert_eq!(images.get(1, 0).expect("kept").0.data, b"AAAABBBBCC==");
    }

    #[test]
    fn a_delete_aborts_a_transmission() {
        let mut images = Images::default();
        run(&mut images, "i=1,f=100,m=1;AAAA");
        run(&mut images, "a=d");
        assert_eq!(run(&mut images, "m=0;BBBB"), None);
        assert!(images.entries.is_empty());
    }

    #[test]
    fn sending_an_id_again_makes_a_new_image_without_placements() {
        let mut images = Images::default();
        run(&mut images, "a=T,U=1,i=1,f=100,c=1,r=1;AAAA");
        let first = images.get(1, 0).expect("kept").0.id;
        run(&mut images, "a=T,U=1,i=1,f=100,c=1,r=1;AAAA");
        assert_ne!(images.get(1, 0).expect("kept").0.id, first);
        run(&mut images, "i=1,f=100;AAAA");
        assert!(images.get(1, 0).is_none());
        assert_eq!((images.entries.len(), images.bytes), (1, 4));
    }

    #[test]
    fn queries_are_answered_and_keep_nothing() {
        let mut images = Images::default();
        for (body, wanted) in [
            ("i=31,s=1,v=1,a=q,t=d,f=24;AAAA", "i=31;OK"),
            ("a=q,i=32,e=T,U=1", "i=32,e=T,U=1;OK"),
            ("a=q,i=33,e=f", "i=33;OK"),
            (
                "i=34,s=1,v=1,a=q,t=s,f=24;AAAA",
                "i=34;EINVAL:only direct transmission is supported",
            ),
        ] {
            assert_eq!(run(&mut images, body), reply(wanted), "{body}");
        }
        assert!(images.entries.is_empty());
    }

    #[test]
    fn replies_can_be_silenced() {
        let mut images = Images::default();
        for body in [
            "i=1,f=100,q=1;AAAA",
            "i=1,f=100,q=2;AAAA",
            "a=p,i=9,U=1,c=1,r=1,q=2",
            "f=100;AAAA",
        ] {
            assert_eq!(run(&mut images, body), None, "{body}");
        }
        assert!(run(&mut images, "a=p,i=9,U=1,c=1,r=1,q=1").is_some());
        assert_eq!(images.command(b"i=1,f=100;AAAA", false), None);
        assert_eq!(images.command(b"a=q,i=1,e=T,U=1", false), None);
    }

    #[test]
    fn what_is_not_supported_is_refused() {
        let mut images = Images::default();
        for body in [
            "i=1,f=100,t=f;AAAA",
            "i=1,f=8,s=1,v=1;AAAA",
            "i=1,f=24;AAAA",
            "a=T,i=1,f=100;AAAA",
            "a=T,U=1,i=1,f=100;AAAA",
            "a=f,i=1;AAAA",
            "a=d,d=n,i=1",
            "I=1,f=100;AAAA",
            "i=1,f=100;AA\x1b]0;x",
            "i=1,f=100;AA==AAAA",
            "i=1,f=100;",
            "i=1,f=x;AAAA",
        ] {
            let answer = run(&mut images, body).unwrap_or_default();
            assert!(answer.contains(";EINVAL:"), "{body}: {answer}");
        }
        assert!(images.entries.is_empty());
    }

    #[test]
    fn deletes_take_placements_and_then_data() {
        let mut images = Images::default();
        run(&mut images, "a=T,U=1,i=1,p=1,f=100,c=1,r=1;AAAA");
        run(&mut images, "a=p,U=1,i=1,p=2,c=1,r=1");
        run(&mut images, "a=d");
        assert!(images.get(1, 1).is_some());
        run(&mut images, "a=d,d=I,i=1,p=1");
        assert!(images.get(1, 1).is_none());
        assert!(images.get(1, 2).is_some());
        run(&mut images, "a=d,d=i,i=1");
        assert!(images.get(1, 0).is_none());
        assert_eq!(images.entries.len(), 1);
        run(&mut images, "a=d,d=I,i=1");
        assert_eq!((images.entries.len(), images.bytes), (0, 0));
    }

    #[test]
    fn the_oldest_images_make_room() {
        let mut images = Images::default();
        let data = "A".repeat(QUOTA / 2);
        for id in 1..=3 {
            run(&mut images, &format!("a=T,U=1,i={id},f=100,c=1,r=1;{data}"));
        }
        assert!(images.get(1, 0).is_none());
        assert!(images.get(2, 0).is_some());
        assert_eq!(images.bytes, QUOTA);

        let huge = "A".repeat(QUOTA + 4);
        let answer = run(&mut images, &format!("i=4,f=100;{huge}"));
        assert_eq!(answer, reply("i=4;EFBIG:image too large"));
        assert_eq!(images.entries.len(), 2);
    }
}
