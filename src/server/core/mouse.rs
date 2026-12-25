//! Mouse reports: read from the host in the SGR encoding, written to a program
//! in the one it asked for.

use crate::term::{MouseModes, Reports};

const PREFIX: &[u8] = b"\x1b[<";
/// The longest a report may run before it is given up on.
const LIMIT: usize = 32;

const SHIFT_ALT_CTRL: u16 = 4 | 8 | 16;
const MOTION: u16 = 32;
const WHEEL: u16 = 64;
/// The button bits the legacy encoding sets on a release.
const RELEASED: u16 = 3;
/// What the legacy encoding adds to each value to make it a byte.
const LEGACY_OFFSET: u16 = 32;
/// The last column or row, counted from 1, that the legacy encoding can hold.
const LEGACY_MAX: u16 = 223;

/// One mouse event, at a cell counted from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Mouse {
    /// The button and modifier bits, as the host sent them.
    code: u16,
    pub(super) col: u16,
    pub(super) row: u16,
    release: bool,
}

/// What an event is, whatever modifiers are held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The left, middle or right button, as 0, 1 or 2.
    Press(u8),
    Release,
    Drag,
    WheelUp,
    WheelDown,
    Other,
}

/// What the bytes at the start of some input are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Read {
    /// A report, and the bytes it took.
    Report(Mouse, usize),
    /// The start of a report whose end has not arrived.
    Partial,
    /// Not a report; this many bytes are to be dropped.
    Invalid(usize),
}

/// Reads the report at the start of `input`, which starts with `ESC[<`.
pub(super) fn read(input: &[u8]) -> Read {
    let seen = &input[..input.len().min(LIMIT)];
    let end = seen
        .iter()
        .skip(PREFIX.len())
        .position(|&byte| !(byte.is_ascii_digit() || byte == b';'))
        .map(|at| at + PREFIX.len());
    let Some(end) = end else {
        return if input.len() < LIMIT {
            Read::Partial
        } else {
            Read::Invalid(LIMIT)
        };
    };
    let release = match input[end] {
        b'M' => false,
        b'm' => true,
        // The final byte of another sequence goes with it; anything else may
        // start the next key.
        0x40..=0x7e => return Read::Invalid(end + 1),
        _ => return Read::Invalid(end),
    };
    match parse(&input[PREFIX.len()..end], release) {
        Some(mouse) => Read::Report(mouse, end + 1),
        None => Read::Invalid(end + 1),
    }
}

/// The `code;col;row` of a report, the cell counted from 1.
fn parse(parameters: &[u8], release: bool) -> Option<Mouse> {
    let mut fields = std::str::from_utf8(parameters)
        .ok()?
        .split(';')
        .map(|field| field.parse::<u16>().ok());
    let mouse = Mouse {
        code: fields.next()??,
        col: fields.next()??.checked_sub(1)?,
        row: fields.next()??.checked_sub(1)?,
        release,
    };
    fields.next().is_none().then_some(mouse)
}

impl Mouse {
    pub(super) fn kind(self) -> Kind {
        let code = self.code & !SHIFT_ALT_CTRL;
        match code {
            _ if self.release => Kind::Release,
            0..=2 => Kind::Press(code as u8),
            _ if (MOTION..=MOTION + 2).contains(&code) => Kind::Drag,
            WHEEL => Kind::WheelUp,
            _ if code == WHEEL + 1 => Kind::WheelDown,
            _ => Kind::Other,
        }
    }

    /// The bytes that tell a program with `modes` of this event at `col` and
    /// `row` of its pane, if it is to be told.
    pub(super) fn report(self, modes: MouseModes, col: u16, row: u16) -> Option<Vec<u8>> {
        match modes.reports {
            Reports::Off => return None,
            Reports::Clicks if self.kind() == Kind::Drag => return None,
            Reports::Clicks | Reports::Drags => {}
        }
        let (col, row) = (col.checked_add(1)?, row.checked_add(1)?);
        if modes.sgr {
            let end = if self.release { 'm' } else { 'M' };
            return Some(format!("\x1b[<{};{col};{row}{end}", self.code).into_bytes());
        }
        if col > LEGACY_MAX || row > LEGACY_MAX {
            return None;
        }
        let code = if self.release {
            self.code | RELEASED
        } else {
            self.code
        };
        let byte = |value: u16| u8::try_from(value.checked_add(LEGACY_OFFSET)?).ok();
        Some(vec![0x1b, b'[', b'M', byte(code)?, byte(col)?, byte(row)?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(code: u16, release: bool) -> Mouse {
        Mouse {
            code,
            col: 0,
            row: 0,
            release,
        }
    }

    fn modes(reports: Reports, sgr: bool) -> MouseModes {
        MouseModes {
            reports,
            sgr,
            ..MouseModes::default()
        }
    }

    #[test]
    fn reads_a_report_and_leaves_what_follows() {
        let expected = Mouse {
            code: 0,
            col: 11,
            row: 4,
            release: false,
        };
        assert_eq!(read(b"\x1b[<0;12;5Mx"), Read::Report(expected, 10));
        let released = Mouse {
            release: true,
            ..expected
        };
        assert_eq!(read(b"\x1b[<0;12;5m"), Read::Report(released, 10));
    }

    #[test]
    fn waits_for_the_end_of_a_report() {
        for input in [&b"\x1b[<"[..], b"\x1b[<0;", b"\x1b[<0;12;5"] {
            assert_eq!(read(input), Read::Partial, "{input:?}");
        }
    }

    #[test]
    fn drops_what_is_not_a_report() {
        assert_eq!(read(b"\x1b[<0;1Mx"), Read::Invalid(7));
        assert_eq!(read(b"\x1b[<0;1;1;1M"), Read::Invalid(11));
        assert_eq!(read(b"\x1b[<0;0;1M"), Read::Invalid(9));
        assert_eq!(read(b"\x1b[<99999;1;1M"), Read::Invalid(13));
        assert_eq!(read(b"\x1b[<0;1~"), Read::Invalid(7));
        // The escape of the next key is kept.
        assert_eq!(read(b"\x1b[<0;1\x1b[A"), Read::Invalid(6));
        let endless = [&b"\x1b[<"[..], &[b'1'; 40]].concat();
        assert_eq!(read(&endless), Read::Invalid(LIMIT));
    }

    #[test]
    fn names_events_whatever_modifiers_are_held() {
        for (code, kind) in [
            (0, Kind::Press(0)),
            (2, Kind::Press(2)),
            (16, Kind::Press(0)),
            (32, Kind::Drag),
            (32 + 4, Kind::Drag),
            (35, Kind::Other),
            (64, Kind::WheelUp),
            (65 + 8, Kind::WheelDown),
            (66, Kind::Other),
            (128, Kind::Other),
        ] {
            assert_eq!(mouse(code, false).kind(), kind, "{code}");
        }
        assert_eq!(mouse(0, true).kind(), Kind::Release);
    }

    #[test]
    fn reports_in_sgr_with_the_modifiers() {
        let sgr = modes(Reports::Clicks, true);
        assert_eq!(
            mouse(16, false).report(sgr, 2, 3).unwrap(),
            b"\x1b[<16;3;4M"
        );
        assert_eq!(
            mouse(0, true).report(sgr, 299, 0).unwrap(),
            b"\x1b[<0;300;1m"
        );
    }

    #[test]
    fn reports_in_the_legacy_encoding_up_to_its_limit() {
        let legacy = modes(Reports::Clicks, false);
        assert_eq!(mouse(0, false).report(legacy, 0, 1).unwrap(), b"\x1b[M !\"");
        assert_eq!(mouse(0, true).report(legacy, 0, 0).unwrap(), b"\x1b[M#!!");
        assert_eq!(
            mouse(0, false).report(legacy, 222, 222).unwrap(),
            [0x1b, b'[', b'M', 32, 255, 255]
        );
        assert_eq!(mouse(0, false).report(legacy, 223, 0), None);
        assert_eq!(mouse(0, false).report(legacy, 0, 223), None);
    }

    #[test]
    fn reports_only_what_the_program_asked_for() {
        let off = modes(Reports::Off, true);
        assert_eq!(mouse(0, false).report(off, 0, 0), None);
        let clicks = modes(Reports::Clicks, true);
        assert_eq!(mouse(32, false).report(clicks, 0, 0), None);
        let drags = modes(Reports::Drags, true);
        assert!(mouse(32, false).report(drags, 0, 0).is_some());
    }
}
