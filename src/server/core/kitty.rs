//! Keys in the kitty keyboard protocol, as emaki's own modes need them.

const ESC: u8 = 0x1b;

const SHIFT: u32 = 1;
const CTRL: u32 = 4;
/// Caps Lock and Num Lock, which change no binding.
const LOCKS: u32 = 64 | 128;

/// The event type of a key being let go.
const RELEASE: u32 = 3;

/// What a kitty key means to a mode that reads legacy keys.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Read {
    /// The bytes a terminal without the protocol sends for it.
    Legacy(Vec<u8>),
    /// A release, or a lock or modifier key on its own.
    Silent,
}

/// The kitty key at the start of `input`, and its length. `None` if it is not
/// one, or has no legacy form.
pub(super) fn read(input: &[u8]) -> Option<(Read, usize)> {
    let rest = input.strip_prefix(&[ESC, b'['])?;
    let end = rest
        .iter()
        .position(|byte| !matches!(byte, b'0'..=b'9' | b':' | b';'))?;
    let params = str::from_utf8(&rest[..end]).ok()?;
    let mut fields = params.split(';');
    let mut key = fields.next()?.split(':');
    let mods = fields.next();
    let text = fields.next();
    if fields.next().is_some() {
        return None;
    }

    let mut subfields = mods.unwrap_or("").split(':');
    let bits = number(subfields.next())?.unwrap_or(1).checked_sub(1)? & !LOCKS;
    let event = number(subfields.next())?.unwrap_or(1);
    if subfields.next().is_some() {
        return None;
    }

    let code = number(key.next())??;
    let shifted = number(key.next())?;
    let _base = number(key.next())?;
    if key.next().is_some() {
        return None;
    }

    let read = match rest[end] {
        b'u' => {
            if event == RELEASE || matches!(code, 57358..=57360 | 57441..=57454) {
                Read::Silent
            } else {
                Read::Legacy(legacy(code, shifted, text.unwrap_or(""), bits)?)
            }
        }
        // Without modifiers these are legacy keys already.
        last @ (b'A'..=b'D' | b'~') => {
            let code_fits = match last {
                b'~' => matches!(code, 5 | 6),
                _ => code == 1,
            };
            if !code_fits || mods.is_none() || shifted.is_some() || text.is_some() {
                return None;
            }
            if event == RELEASE {
                Read::Silent
            } else if bits != 0 {
                return None;
            } else if last == b'~' {
                Read::Legacy(vec![ESC, b'[', b'0' + code as u8, b'~'])
            } else {
                Read::Legacy(vec![ESC, b'[', last])
            }
        }
        _ => return None,
    };
    Some((read, 2 + end + 1))
}

/// A number that may be left out. The outer `None` is one that does not fit.
fn number(field: Option<&str>) -> Option<Option<u32>> {
    match field {
        None | Some("") => Some(None),
        Some(digits) => digits.parse().ok().map(Some),
    }
}

/// The legacy bytes of a `CSI u` key held with the modifiers in `bits`.
fn legacy(code: u32, shifted: Option<u32>, text: &str, bits: u32) -> Option<Vec<u8>> {
    if bits & !(SHIFT | CTRL) != 0 || bits == SHIFT | CTRL {
        return None;
    }
    let shift = bits == SHIFT;
    if bits == CTRL {
        let letter = u8::try_from(code).ok()?;
        return match letter {
            // `Ctrl-i` and `Ctrl-m` would read as Tab and Enter.
            b'i' | b'm' => None,
            b'a'..=b'z' => Some(vec![letter - b'a' + 1]),
            b' ' => Some(vec![0]),
            _ => None,
        };
    }
    let bytes: &[u8] = match code {
        27 => b"\x1b",
        13 | 57414 => b"\r",
        9 if shift => b"\x1b[Z",
        9 => b"\t",
        127 => b"\x7f",
        32 => b" ",
        57417 if !shift => b"\x1b[D",
        57418 if !shift => b"\x1b[C",
        57419 if !shift => b"\x1b[A",
        57420 if !shift => b"\x1b[B",
        57421 if !shift => b"\x1b[5~",
        57422 if !shift => b"\x1b[6~",
        _ => return typed(code, shifted, text, shift).map(String::into_bytes),
    };
    Some(bytes.to_vec())
}

/// The characters a text key types.
fn typed(code: u32, shifted: Option<u32>, text: &str, shift: bool) -> Option<String> {
    if let Some(shifted) = shifted.filter(|_| shift) {
        return printable(shifted).map(String::from);
    }
    if !text.is_empty() {
        return text
            .split(':')
            .map(|point| printable(point.parse().ok()?))
            .collect();
    }
    let key = match code {
        // The keypad's digits.
        57399..=57408 => char::from_digit(code - 57399, 10)?,
        _ => printable(code)?,
    };
    match shift {
        false => Some(key.into()),
        true => key
            .is_ascii_alphabetic()
            .then(|| key.to_ascii_uppercase().into()),
    }
}

/// `point` as a character, unless it is a control or one of the protocol's
/// functional keys, which are in the private use area.
fn printable(point: u32) -> Option<char> {
    let key = char::from_u32(point)?;
    (!key.is_control() && !(0xe000..=0xf8ff).contains(&point)).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kitty_keys_are_read_as_legacy_bytes() {
        let legacy = |bytes: &str, length| Some((Read::Legacy(bytes.into()), length));
        let silent = |length| Some((Read::Silent, length));
        let table: &[(&str, Option<(Read, usize)>)] = &[
            // Special keys.
            ("\x1b[27u", legacy("\x1b", 5)),
            ("\x1b[13u", legacy("\r", 5)),
            ("\x1b[13;2u", legacy("\r", 7)),
            ("\x1b[9u", legacy("\t", 4)),
            ("\x1b[9;2u", legacy("\x1b[Z", 6)),
            ("\x1b[127u", legacy("\x7f", 6)),
            ("\x1b[32u", legacy(" ", 5)),
            // Text.
            ("\x1b[97u", legacy("a", 5)),
            ("\x1b[97;2u", legacy("A", 7)),
            ("\x1b[53:37;2u", legacy("%", 10)),
            ("\x1b[53;2;37u", legacy("%", 10)),
            ("\x1b[53;2u", None),
            ("\x1b[97;65;65u", legacy("A", 11)),
            ("\x1b[1092::97u", legacy("ф", 11)),
            ("\x1b[0;;104:105u", legacy("hi", 13)),
            ("\x1b[97;1:2u", legacy("a", 9)),
            // Control.
            ("\x1b[98;5u", legacy("\x02", 7)),
            ("\x1b[98;197u", legacy("\x02", 9)),
            ("\x1b[32;5u", legacy("\0", 7)),
            ("\x1b[105;5u", None),
            ("\x1b[109;5u", None),
            ("\x1b[13;5u", None),
            // Modifiers with no legacy form.
            ("\x1b[97;3u", None),
            ("\x1b[97;9u", None),
            ("\x1b[97;6u", None),
            // The keypad.
            ("\x1b[57399u", legacy("0", 8)),
            ("\x1b[57408u", legacy("9", 8)),
            ("\x1b[57414u", legacy("\r", 8)),
            ("\x1b[57419u", legacy("\x1b[A", 8)),
            ("\x1b[57422u", legacy("\x1b[6~", 8)),
            ("\x1b[57423u", None),
            // Arrows and pages.
            ("\x1b[1;1A", legacy("\x1b[A", 6)),
            ("\x1b[1;129:2D", legacy("\x1b[D", 10)),
            ("\x1b[5;1:1~", legacy("\x1b[5~", 8)),
            ("\x1b[6;65~", legacy("\x1b[6~", 7)),
            ("\x1b[1;5A", None),
            ("\x1b[A", None),
            ("\x1b[5~", None),
            ("\x1b[3;1~", None),
            // Releases, locks and modifiers.
            ("\x1b[98;5:3u", silent(9)),
            ("\x1b[97;3:3u", silent(9)),
            ("\x1b[1;5:3B", silent(8)),
            ("\x1b[6;1:3~", silent(8)),
            ("\x1b[57358u", silent(8)),
            ("\x1b[57442;5u", silent(10)),
            // Only the first key is read.
            ("\x1b[97ud", legacy("a", 5)),
            // Cut, or not a key.
            ("", None),
            ("a", None),
            ("\x1b", None),
            ("\x1b[", None),
            ("\x1b[97", None),
            ("\x1b[97;5", None),
            ("\x1b[u", None),
            ("\x1b[?1u", None),
            ("\x1b[97;0u", None),
            ("\x1b[97;1;1;1u", None),
            // Numbers that do not fit.
            ("\x1b[4294967296u", None),
            ("\x1b[97;4294967296u", None),
            ("\x1b[97;1;4294967296u", None),
            ("\x1b[1114112u", None),
        ];
        for (input, expected) in table {
            assert_eq!(&read(input.as_bytes()), expected, "{input:?}");
        }
    }
}
