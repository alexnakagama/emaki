//! The host terminal's colours, as told to programs that ask.

/// A colour as the host terminal shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// A colour a program can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourId {
    Foreground,
    Background,
    Cursor,
    Palette(u8),
}

/// What is known of the host terminal's colours.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Colours {
    foreground: Option<Rgb>,
    background: Option<Rgb>,
    cursor: Option<Rgb>,
    /// The first 16 of the palette; the rest are the same everywhere.
    ansi: [Option<Rgb>; 16],
}

impl Colours {
    /// Records a colour. Palette entries from 16 up are fixed and ignored.
    pub fn set(&mut self, id: ColourId, colour: Rgb) {
        let slot = match id {
            ColourId::Foreground => &mut self.foreground,
            ColourId::Background => &mut self.background,
            ColourId::Cursor => &mut self.cursor,
            ColourId::Palette(index) => match self.ansi.get_mut(usize::from(index)) {
                Some(slot) => slot,
                None => return,
            },
        };
        *slot = Some(colour);
    }

    /// The colour, if known. An unknown cursor colour is the foreground.
    pub fn get(&self, id: ColourId) -> Option<Rgb> {
        match id {
            ColourId::Foreground => self.foreground,
            ColourId::Background => self.background,
            ColourId::Cursor => self.cursor.or(self.foreground),
            ColourId::Palette(index @ 0..16) => self.ansi[usize::from(index)],
            ColourId::Palette(index @ 16..232) => Some(cube(index - 16)),
            ColourId::Palette(index) => Some(grey(index - 232)),
        }
    }
}

/// An entry of xterm's 6×6×6 colour cube.
fn cube(index: u8) -> Rgb {
    let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
    Rgb {
        r: level(index / 36),
        g: level(index / 6 % 6),
        b: level(index % 6),
    }
}

/// A step of xterm's 24 greys.
fn grey(step: u8) -> Rgb {
    let level = 8 + 10 * step;
    Rgb {
        r: level,
        g: level,
        b: level,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    #[test]
    fn what_was_set_is_returned() {
        let mut colours = Colours::default();
        let ids = [
            ColourId::Foreground,
            ColourId::Background,
            ColourId::Cursor,
            ColourId::Palette(0),
            ColourId::Palette(15),
        ];
        for id in ids {
            assert_eq!(colours.get(id), None);
        }
        for (n, id) in (0..).zip(ids) {
            colours.set(id, rgb(n, n, n));
        }
        for (n, id) in (0..).zip(ids) {
            assert_eq!(colours.get(id), Some(rgb(n, n, n)));
        }
    }

    #[test]
    fn an_unknown_cursor_is_the_foreground() {
        let mut colours = Colours::default();
        colours.set(ColourId::Foreground, rgb(1, 2, 3));
        assert_eq!(colours.get(ColourId::Cursor), Some(rgb(1, 2, 3)));
    }

    #[test]
    fn the_cube_and_greys_are_computed() {
        let mut colours = Colours::default();
        // Fixed, so this changes nothing.
        colours.set(ColourId::Palette(16), rgb(9, 9, 9));
        for (index, wanted) in [
            (16, rgb(0, 0, 0)),
            (67, rgb(95, 135, 175)),
            (231, rgb(255, 255, 255)),
            (232, rgb(8, 8, 8)),
            (255, rgb(238, 238, 238)),
        ] {
            assert_eq!(colours.get(ColourId::Palette(index)), Some(wanted));
        }
    }
}
