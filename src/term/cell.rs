//! Translates the backend's cells into ours.

use alacritty_terminal::term::cell::{Cell as GridCell, Flags};
use alacritty_terminal::vte::ansi::{Color as GridColor, NamedColor};

use super::{Attrs, Cell, CellWidth, Color, Link, Underline};

/// Stands for a part of an image, in the kitty graphics protocol.
pub(super) const PLACEHOLDER: char = '\u{10EEEE}';

/// A placeholder is blank until its image is looked up.
pub(super) fn convert(cell: &GridCell) -> Cell {
    let flags = cell.flags;
    let width = if flags.contains(Flags::WIDE_CHAR) {
        CellWidth::Wide
    } else if flags.contains(Flags::WIDE_CHAR_SPACER) {
        CellWidth::Spacer
    } else {
        CellWidth::Narrow
    };
    // A leading spacer pads a line whose wide character wrapped to the next.
    let blank = width == CellWidth::Spacer
        || flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
        || cell.c == PLACEHOLDER;
    Cell {
        // The grid keeps tabs as '\t', which would move the host's cursor.
        ch: if blank || cell.c == '\t' { ' ' } else { cell.c },
        zerowidth: cell
            .zerowidth()
            .filter(|chars| !blank && !chars.is_empty())
            .map(Box::from),
        fg: color(cell.fg),
        bg: color(cell.bg),
        attrs: attrs(cell),
        width,
        link: cell.hyperlink().map(Link::from_backend),
        image: None,
    }
}

pub(super) fn color(color: GridColor) -> Color {
    match color {
        GridColor::Indexed(index) => Color::Indexed(index),
        GridColor::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        GridColor::Named(name) => named(name),
    }
}

/// Dim names map to their base colour; `Attrs::dim` carries the dimming.
fn named(name: NamedColor) -> Color {
    use NamedColor::*;
    let index = match name {
        Black | DimBlack => 0,
        Red | DimRed => 1,
        Green | DimGreen => 2,
        Yellow | DimYellow => 3,
        Blue | DimBlue => 4,
        Magenta | DimMagenta => 5,
        Cyan | DimCyan => 6,
        White | DimWhite => 7,
        BrightBlack => 8,
        BrightRed => 9,
        BrightGreen => 10,
        BrightYellow => 11,
        BrightBlue => 12,
        BrightMagenta => 13,
        BrightCyan => 14,
        BrightWhite => 15,
        Foreground | Background | Cursor | BrightForeground | DimForeground => {
            return Color::Default;
        }
    };
    Color::Indexed(index)
}

fn attrs(cell: &GridCell) -> Attrs {
    let flags = cell.flags;
    let underline = [
        (Flags::UNDERLINE, Underline::Single),
        (Flags::DOUBLE_UNDERLINE, Underline::Double),
        (Flags::UNDERCURL, Underline::Curly),
        (Flags::DOTTED_UNDERLINE, Underline::Dotted),
        (Flags::DASHED_UNDERLINE, Underline::Dashed),
    ]
    .into_iter()
    .find_map(|(flag, style)| flags.contains(flag).then_some(style));
    Attrs {
        bold: flags.contains(Flags::BOLD),
        dim: flags.contains(Flags::DIM),
        italic: flags.contains(Flags::ITALIC),
        inverse: flags.contains(Flags::INVERSE),
        hidden: flags.contains(Flags::HIDDEN),
        strikeout: flags.contains(Flags::STRIKEOUT),
        underline,
        // Invisible without an underline, so it would only cost redraws.
        underline_color: underline
            .and(cell.underline_color())
            .map_or(Color::Default, color),
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::term::cell::Hyperlink;
    use alacritty_terminal::vte::ansi::Rgb;

    use super::*;

    fn grid_cell(c: char, flags: Flags) -> GridCell {
        GridCell {
            c,
            flags,
            ..GridCell::default()
        }
    }

    #[test]
    fn blank_cell_is_default() {
        assert_eq!(convert(&GridCell::default()), Cell::default());
    }

    #[test]
    fn colors() {
        let rgb = Rgb { r: 1, g: 2, b: 3 };
        assert_eq!(color(GridColor::Spec(rgb)), Color::Rgb(1, 2, 3));
        assert_eq!(color(GridColor::Indexed(200)), Color::Indexed(200));
        assert_eq!(named(NamedColor::Black), Color::Indexed(0));
        assert_eq!(named(NamedColor::BrightWhite), Color::Indexed(15));
        assert_eq!(named(NamedColor::DimRed), Color::Indexed(1));
        assert_eq!(named(NamedColor::Cursor), Color::Default);
        assert_eq!(named(NamedColor::DimForeground), Color::Default);
    }

    #[test]
    fn attributes() {
        let flags = Flags::DIM_BOLD | Flags::UNDERCURL | Flags::STRIKEOUT;
        let got = attrs(&grid_cell('x', flags));
        let want = Attrs {
            bold: true,
            dim: true,
            strikeout: true,
            underline: Some(Underline::Curly),
            ..Attrs::default()
        };
        assert_eq!(got, want);
    }

    #[test]
    fn underline_colors() {
        let underlined = |flags, color| {
            let mut cell = grid_cell('x', flags);
            cell.set_underline_color(color);
            attrs(&cell).underline_color
        };
        let red = Some(GridColor::Indexed(1));
        assert_eq!(underlined(Flags::UNDERCURL, red), Color::Indexed(1));
        assert_eq!(underlined(Flags::UNDERCURL, None), Color::Default);
        assert_eq!(underlined(Flags::empty(), red), Color::Default);
    }

    #[test]
    fn widths_and_spacers() {
        let wide = convert(&grid_cell('漢', Flags::WIDE_CHAR));
        assert_eq!((wide.ch, wide.width), ('漢', CellWidth::Wide));
        let spacer = convert(&grid_cell(' ', Flags::WIDE_CHAR_SPACER));
        assert_eq!(spacer.width, CellWidth::Spacer);
        let leading = convert(&grid_cell('x', Flags::LEADING_WIDE_CHAR_SPACER));
        assert_eq!((leading.ch, leading.width), (' ', CellWidth::Narrow));
    }

    #[test]
    fn links_are_carried_by_spacers_too() {
        let link = Hyperlink::new(Some("a"), "https://example.com".to_owned());
        for flags in [Flags::empty(), Flags::WIDE_CHAR_SPACER] {
            let mut cell = grid_cell('x', flags);
            cell.set_hyperlink(Some(link.clone()));
            let got = convert(&cell).link;
            assert_eq!(got, Some(Link::new("a", "https://example.com")));
        }
    }

    #[test]
    fn combining_characters_and_tabs() {
        let mut cell = grid_cell('e', Flags::empty());
        cell.push_zerowidth('\u{301}');
        assert_eq!(convert(&cell).zerowidth.as_deref(), Some(&['\u{301}'][..]));
        assert_eq!(convert(&grid_cell('\t', Flags::empty())).ch, ' ');
    }
}
