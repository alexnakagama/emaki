//! What the server asks a client's terminal, and reads back out of its input.

use crate::term::{ColourId, Colours, Rgb};

/// An OSC sequence that asks for one colour.
macro_rules! ask {
    ($what:literal) => {
        concat!("\x1b]", $what, ";?\x1b\\")
    };
}

/// Asks for the foreground, background, cursor and first 16 palette colours,
/// whether images can be placed as placeholders, and the terminal's name.
pub const QUERY: &[u8] = concat!(
    ask!("10"),
    ask!("11"),
    ask!("12"),
    ask!("4;0"),
    ask!("4;1"),
    ask!("4;2"),
    ask!("4;3"),
    ask!("4;4"),
    ask!("4;5"),
    ask!("4;6"),
    ask!("4;7"),
    ask!("4;8"),
    ask!("4;9"),
    ask!("4;10"),
    ask!("4;11"),
    ask!("4;12"),
    ask!("4;13"),
    ask!("4;14"),
    ask!("4;15"),
    // kitty's feature query, about `a=T,U=1`, and then XTVERSION, as older
    // terminals with placeholders do not know the former.
    "\x1b_Gi=31,a=q,e=T,U=1\x1b\\",
    "\x1b[>q",
)
.as_bytes();

/// One bit for each of the 19 colours asked for.
const ALL: u32 = (1 << 19) - 1;

/// The most of a cut reply that is held back.
const LIMIT: usize = 64;

/// How the replies about images start: to the feature query, and to XTVERSION.
const FEATURES: &[u8] = b"\x1b_Gi=";
const NAME: &[u8] = b"\x1bP>|";

/// The terminals known to draw placeholders, by the start of their names.
const KNOWN: [&str; 2] = ["kitty", "ghostty"];

/// The longest reply about images that is waited for; names can be long.
const GRAPHICS_LIMIT: usize = 256;

/// Takes every focus report out of `input`. Returns the rest, and what the
/// last report said: whether the client's terminal has the focus. A report cut
/// across reads passes, as `ESC [` is also what Alt-[ sends.
pub fn take_focus(mut input: Vec<u8>) -> (Vec<u8>, Option<bool>) {
    let mut focused = None;
    let (mut at, mut kept) = (0, 0);
    while at < input.len() {
        if let [0x1b, b'[', report @ (b'I' | b'O'), ..] = input[at..] {
            focused = Some(report == b'I');
            at += 3;
        } else {
            input[kept] = input[at];
            kept += 1;
            at += 1;
        }
    }
    input.truncate(kept);
    (input, focused)
}

/// The replies still awaited from one client's terminal.
#[derive(Debug, Default)]
pub struct Replies {
    answered: u32,
    /// The start of a reply whose end has not arrived.
    held: Vec<u8>,
}

impl Replies {
    /// Records the replies found in `input` and returns the rest, in order.
    pub fn take(&mut self, input: Vec<u8>, colours: &mut Colours) -> Vec<u8> {
        if self.answered == ALL {
            return input;
        }
        let mut bytes = std::mem::take(&mut self.held);
        bytes.extend(input);
        let mut typed = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() && self.answered != ALL {
            match scan(&bytes[at..]) {
                Scan::Reply { id, colour, length } => {
                    colours.set(id, colour);
                    self.answered |= bit(id);
                    at += length;
                }
                Scan::Cut => {
                    self.held = bytes.split_off(at);
                    return typed;
                }
                Scan::Other => {
                    typed.push(bytes[at]);
                    at += 1;
                }
            }
        }
        typed.extend_from_slice(&bytes[at..]);
        typed
    }
}

/// What one client's terminal has said of showing images.
#[derive(Debug, Default)]
pub struct GraphicsReplies {
    features: bool,
    name: bool,
    supported: bool,
    /// The start of a reply whose end has not arrived.
    held: Vec<u8>,
}

impl GraphicsReplies {
    /// Takes the replies out of `input`. Returns the rest, in order, and, if
    /// there was a reply, whether the terminal is now known to show images.
    pub fn take(&mut self, input: Vec<u8>) -> (Vec<u8>, Option<bool>) {
        if self.features && self.name {
            return (input, None);
        }
        let mut bytes = std::mem::take(&mut self.held);
        bytes.extend(input);
        let mut typed = Vec::with_capacity(bytes.len());
        let mut heard = false;
        let mut at = 0;
        while at < bytes.len() {
            let rest = &bytes[at..];
            match (frame(rest, FEATURES), frame(rest, NAME)) {
                (Framed::Whole(body, length), _) => {
                    self.features = true;
                    self.supported |= confirms(body);
                    heard = true;
                    at += length;
                }
                (_, Framed::Whole(body, length)) => {
                    self.name = true;
                    self.supported |= known(body);
                    heard = true;
                    at += length;
                }
                (Framed::Cut, _) | (_, Framed::Cut) => {
                    self.held = bytes.split_off(at);
                    break;
                }
                _ => {
                    typed.push(rest[0]);
                    at += 1;
                }
            }
        }
        (typed, heard.then_some(self.supported))
    }
}

/// What some input starts with, looking for one kind of reply about images.
enum Framed<'a> {
    /// What lies between the reply's start and its `ST`, and its whole length.
    Whole(&'a [u8], usize),
    Cut,
    Other,
}

fn frame<'a>(bytes: &'a [u8], start: &[u8]) -> Framed<'a> {
    let common = bytes.len().min(start.len());
    // Alt-_ and Alt-P are two of these bytes, so fewer than three are not held.
    if common < 3 || bytes[..common] != start[..common] {
        return Framed::Other;
    }
    let window = &bytes[..bytes.len().min(GRAPHICS_LIMIT)];
    for (end, &byte) in window.iter().enumerate().skip(start.len()) {
        match byte {
            0x1b => match window.get(end + 1) {
                Some(b'\\') => return Framed::Whole(&window[start.len()..end], end + 2),
                Some(_) => return Framed::Other,
                None => break,
            },
            b' '..=b'~' => {}
            _ => return Framed::Other,
        }
    }
    if bytes.len() < GRAPHICS_LIMIT {
        Framed::Cut
    } else {
        Framed::Other
    }
}

/// Whether the reply to the feature query says `U=1` is supported.
fn confirms(body: &[u8]) -> bool {
    body.strip_suffix(b";OK")
        .is_some_and(|keys| keys.split(|&byte| byte == b',').any(|key| key == b"U=1"))
}

fn known(name: &[u8]) -> bool {
    KNOWN.iter().any(|known| name.starts_with(known.as_bytes()))
}

/// What some input starts with.
enum Scan {
    /// A whole reply of `length` bytes.
    Reply {
        id: ColourId,
        colour: Rgb,
        length: usize,
    },
    /// What may be a reply, cut short.
    Cut,
    /// Something else.
    Other,
}

fn scan(bytes: &[u8]) -> Scan {
    // `ESC ]` is also what Alt-] sends, so nothing is held before a digit.
    let [0x1b, b']', first, ..] = bytes else {
        return Scan::Other;
    };
    if !first.is_ascii_digit() {
        return Scan::Other;
    }
    let window = &bytes[..bytes.len().min(LIMIT)];
    for (end, &byte) in window.iter().enumerate().skip(2) {
        let length = match byte {
            0x07 => end + 1,
            0x1b => match window.get(end + 1) {
                Some(b'\\') => end + 2,
                Some(_) => return Scan::Other,
                None => break,
            },
            _ if byte.is_ascii_graphic() => continue,
            _ => return Scan::Other,
        };
        return match parse(&window[2..end]) {
            Some((id, colour)) => Scan::Reply { id, colour, length },
            None => Scan::Other,
        };
    }
    if bytes.len() <= LIMIT {
        Scan::Cut
    } else {
        Scan::Other
    }
}

/// Reads what is between `ESC ]` and the end of a reply.
fn parse(body: &[u8]) -> Option<(ColourId, Rgb)> {
    let mut fields = std::str::from_utf8(body).ok()?.split(';');
    let id = match fields.next()? {
        "10" => ColourId::Foreground,
        "11" => ColourId::Background,
        "12" => ColourId::Cursor,
        "4" => {
            let index = fields.next()?.parse().ok().filter(|&index| index < 16)?;
            ColourId::Palette(index)
        }
        _ => return None,
    };
    let colour = parse_colour(fields.next()?)?;
    fields.next().is_none().then_some((id, colour))
}

/// Reads `rgb:r/g/b` or `rgba:r/g/b/a`, dropping the alpha.
fn parse_colour(spec: &str) -> Option<Rgb> {
    let (kind, values) = spec.split_once(':')?;
    let wanted = match kind {
        "rgb" => 3,
        "rgba" => 4,
        _ => return None,
    };
    let channels: Vec<u8> = values.split('/').map(channel).collect::<Option<_>>()?;
    match channels[..] {
        [r, g, b, ..] if channels.len() == wanted => Some(Rgb { r, g, b }),
        _ => None,
    }
}

/// Scales a channel of 1 to 4 hex digits to 8 bits.
fn channel(digits: &str) -> Option<u8> {
    if !(1..=4).contains(&digits.len()) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    let max = (1 << (4 * digits.len())) - 1;
    u8::try_from((value * 255 + max / 2) / max).ok()
}

fn bit(id: ColourId) -> u32 {
    1 << match id {
        ColourId::Palette(index) => u32::from(index),
        ColourId::Foreground => 16,
        ColourId::Background => 17,
        ColourId::Cursor => 18,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: &[u8] = b"\x1b]11;rgb:1212/3434/5656\x1b\\";
    const COLOUR: Rgb = Rgb {
        r: 0x12,
        g: 0x34,
        b: 0x56,
    };

    fn take(replies: &mut Replies, colours: &mut Colours, input: &[u8]) -> Vec<u8> {
        replies.take(input.to_vec(), colours)
    }

    /// What a terminal sends back for `QUERY`.
    fn every_reply() -> Vec<u8> {
        let query = std::str::from_utf8(QUERY).expect("ASCII");
        let (colours, _) = query.split_once("\x1b_").expect("colours come first");
        colours.replace('?', "rgb:12/34/56").into_bytes()
    }

    #[test]
    fn a_reply_cut_anywhere_is_taken_from_what_was_typed() {
        for reply in [REPLY, b"\x1b]11;rgb:12/34/56\x07"] {
            let input = [b"ab", reply, b"cd"].concat();
            for cut in 0..=input.len() {
                let (mut replies, mut colours) = (Replies::default(), Colours::default());
                let mut typed = take(&mut replies, &mut colours, &input[..cut]);
                typed.extend(take(&mut replies, &mut colours, &input[cut..]));
                // Cut after `ESC` or `ESC ]`, it cannot be told from a key.
                if cut == 3 || cut == 4 {
                    assert_eq!(typed, input, "cut at {cut}");
                    assert_eq!(colours.get(ColourId::Background), None);
                } else {
                    assert_eq!(typed, b"abcd", "cut at {cut}");
                    assert_eq!(colours.get(ColourId::Background), Some(COLOUR));
                }
            }
        }
    }

    #[test]
    fn focus_reports_are_taken_and_the_last_one_wins() {
        let taken = |input: &[u8]| take_focus(input.to_vec());
        assert_eq!(taken(b"a\x1b[Ob\x1b[Ic"), (b"abc".to_vec(), Some(true)));
        assert_eq!(taken(b"\x1b[I\x1b[O"), (Vec::new(), Some(false)));
        assert_eq!(taken(b"\x1b\x1b[I"), (b"\x1b".to_vec(), Some(true)));
        for input in [&b"ls\r"[..], b"\x1b[A", b"\x1b[1I", b"a\x1b[", b"\x1b"] {
            assert_eq!(taken(input), (input.to_vec(), None));
        }
    }

    #[test]
    fn alt_bracket_is_not_held() {
        let (mut replies, mut colours) = (Replies::default(), Colours::default());
        for input in [&b"\x1b"[..], b"\x1b]", b"\x1b]x", b"\x1b]1\r"] {
            assert_eq!(take(&mut replies, &mut colours, input), input);
        }
    }

    #[test]
    fn every_reply_to_the_query_is_read() {
        let (mut replies, mut colours) = (Replies::default(), Colours::default());
        assert_eq!(take(&mut replies, &mut colours, &every_reply()), b"");
        for id in [
            ColourId::Foreground,
            ColourId::Background,
            ColourId::Cursor,
            ColourId::Palette(0),
            ColourId::Palette(15),
        ] {
            assert_eq!(colours.get(id), Some(COLOUR));
        }
    }

    #[test]
    fn once_all_are_answered_everything_passes() {
        let (mut replies, mut colours) = (Replies::default(), Colours::default());
        let input = [&every_reply()[..], REPLY, b"\x1b]1"].concat();
        let typed = take(&mut replies, &mut colours, &input);
        assert_eq!(typed, [REPLY, b"\x1b]1"].concat());
        assert_eq!(take(&mut replies, &mut colours, REPLY), REPLY);
    }

    #[test]
    fn channels_of_any_length_are_scaled() {
        let (mut replies, mut colours) = (Replies::default(), Colours::default());
        let input = b"\x1b]10;rgb:f/80/fff\x07\x1b]12;rgba:ffff/0/8000/ffff\x07";
        assert_eq!(take(&mut replies, &mut colours, input), b"");
        assert_eq!(
            colours.get(ColourId::Foreground),
            Some(Rgb {
                r: 255,
                g: 128,
                b: 255
            })
        );
        assert_eq!(
            colours.get(ColourId::Cursor),
            Some(Rgb {
                r: 255,
                g: 0,
                b: 128
            })
        );
    }

    #[test]
    fn what_is_not_a_reply_passes() {
        let (mut replies, mut colours) = (Replies::default(), Colours::default());
        for input in [
            &b"\x1b]52;c;aGk=\x07"[..],
            b"\x1b]11;?\x1b\\",
            b"\x1b]4;16;rgb:1/2/3\x07",
            b"\x1b]11;rgb:1/2\x07",
            b"\x1b]11;rgb:1/2/3/4\x07",
            b"\x1b]11;rgb:12345/2/3\x07",
            b"\x1b]11;rgb:+1/2/3\x07",
            b"\x1b]11;rgb:1/2/3;x\x07",
            b"\x1b]11;rgb:1/2\x1b[A",
        ] {
            assert_eq!(take(&mut replies, &mut colours, input), input);
        }
        assert_eq!(colours, Colours::default());
    }

    #[test]
    fn a_reply_that_never_ends_is_let_go() {
        let (mut replies, mut colours) = (Replies::default(), Colours::default());
        let input = [&b"\x1b]1"[..], &[b'1'; LIMIT - 3]].concat();
        assert_eq!(take(&mut replies, &mut colours, &input), b"");
        let typed = take(&mut replies, &mut colours, b"1");
        assert_eq!(typed, [&input[..], b"1"].concat());
    }

    #[test]
    fn a_terminal_shows_images_if_it_confirms_them_or_is_known() {
        for (reply, shows) in [
            (&b"\x1b_Gi=31,e=T,U=1;OK\x1b\\"[..], true),
            (b"\x1b_Gi=31,e=T;OK\x1b\\", false),
            (b"\x1b_Gi=31;OK\x1b\\", false),
            (b"\x1b_Gi=31,e=T,U=1;EINVAL:x\x1b\\", false),
            (b"\x1bP>|kitty(0.35.2)\x1b\\", true),
            (b"\x1bP>|ghostty 1.0.0\x1b\\", true),
            (b"\x1bP>|foot(1.20.0)\x1b\\", false),
        ] {
            let got = GraphicsReplies::default().take(reply.to_vec());
            assert_eq!(got, (Vec::new(), Some(shows)));
        }
    }

    #[test]
    fn a_yes_is_not_undone_and_both_replies_end_the_search() {
        let mut replies = GraphicsReplies::default();
        let both = b"a\x1b_Gi=31,e=T,U=1;OK\x1b\\b\x1bP>|other\x1b\\c";
        assert_eq!(replies.take(both.to_vec()), (b"abc".to_vec(), Some(true)));
        assert_eq!(replies.take(both.to_vec()), (both.to_vec(), None));
    }

    #[test]
    fn a_graphics_reply_cut_anywhere_is_not_typed() {
        for reply in [
            &b"\x1b_Gi=31,e=T,U=1;OK\x1b\\"[..],
            b"\x1bP>|kitty(0.35.2)\x1b\\",
        ] {
            let input = [b"ab", reply, b"cd"].concat();
            for cut in 0..=input.len() {
                let mut replies = GraphicsReplies::default();
                let (mut typed, first) = replies.take(input[..cut].to_vec());
                let (rest, second) = replies.take(input[cut..].to_vec());
                typed.extend(rest);
                // One or two bytes of it cannot be told from a key.
                if cut == 3 || cut == 4 {
                    assert_eq!(typed, input, "cut at {cut}");
                } else {
                    assert_eq!(typed, b"abcd", "cut at {cut}");
                    assert_eq!(first.or(second), Some(true));
                }
            }
        }
    }

    #[test]
    fn alt_underscore_and_alt_p_are_not_held() {
        let mut replies = GraphicsReplies::default();
        for input in [&b"\x1b_"[..], b"\x1bP", b"\x1b_x", b"\x1b_G\r", b"\x1bP>x"] {
            assert_eq!(replies.take(input.to_vec()), (input.to_vec(), None));
        }
    }
}
