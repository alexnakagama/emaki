//! Encodes a cell's style as an SGR sequence.

use std::io::Write;

use crate::term::{Attrs, Color, ImageCell, Underline};

/// Appends the sequence that selects this style, whatever was selected before.
pub(super) fn write_style(out: &mut Vec<u8>, fg: Color, bg: Color, attrs: Attrs) {
    out.extend_from_slice(b"\x1b[0");
    for (on, code) in [
        (attrs.bold, b";1"),
        (attrs.dim, b";2"),
        (attrs.italic, b";3"),
        (attrs.inverse, b";7"),
        (attrs.hidden, b";8"),
        (attrs.strikeout, b";9"),
    ] {
        if on {
            out.extend_from_slice(code);
        }
    }
    if let Some(underline) = attrs.underline {
        out.extend_from_slice(match underline {
            Underline::Single => b";4",
            Underline::Double => b";4:2",
            Underline::Curly => b";4:3",
            Underline::Dotted => b";4:4",
            Underline::Dashed => b";4:5",
        });
        write_underline_color(out, attrs.underline_color);
    }
    write_color(out, fg, 30);
    write_color(out, bg, 40);
    out.push(b'm');
}

/// Appends the style that tells the host which image and placement the
/// placeholder that follows belongs to: the foreground and the underline colour,
/// 24 bits of id each.
pub(super) fn write_image_style(out: &mut Vec<u8>, image: &ImageCell, bg: Color) {
    let rgb = |id: u32| {
        let [_, r, g, b] = id.to_be_bytes();
        Color::Rgb(r, g, b)
    };
    out.extend_from_slice(b"\x1b[0");
    write_underline_color(out, rgb(image.placement.id));
    write_color(out, rgb(image.image.id), 30);
    write_color(out, bg, 40);
    out.push(b'm');
}

/// `base` is 30 for the foreground and 40 for the background.
fn write_color(out: &mut Vec<u8>, color: Color, base: u8) {
    // Writing to a `Vec` cannot fail.
    let _ = match color {
        Color::Default => Ok(()),
        Color::Indexed(index @ 0..8) => write!(out, ";{}", base + index),
        Color::Indexed(index @ 8..16) => write!(out, ";{}", base + 60 + index - 8),
        Color::Indexed(index) => write!(out, ";{};5;{index}", base + 8),
        Color::Rgb(r, g, b) => write!(out, ";{};2;{r};{g};{b}", base + 8),
    };
}

/// Uses colons, so a host that does not know 58 skips the whole parameter.
fn write_underline_color(out: &mut Vec<u8>, color: Color) {
    // Writing to a `Vec` cannot fail.
    let _ = match color {
        Color::Default => Ok(()),
        Color::Indexed(index) => write!(out, ";58:5:{index}"),
        Color::Rgb(r, g, b) => write!(out, ";58:2::{r}:{g}:{b}"),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(fg: Color, bg: Color, attrs: Attrs) -> String {
        let mut out = Vec::new();
        write_style(&mut out, fg, bg, attrs);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn the_default_style_is_a_reset() {
        let got = style(Color::Default, Color::Default, Attrs::default());
        assert_eq!(got, "\x1b[0m");
    }

    #[test]
    fn colors() {
        for (color, fg, bg) in [
            (Color::Indexed(0), "30", "40"),
            (Color::Indexed(7), "37", "47"),
            (Color::Indexed(8), "90", "100"),
            (Color::Indexed(15), "97", "107"),
            (Color::Indexed(16), "38;5;16", "48;5;16"),
            (Color::Indexed(255), "38;5;255", "48;5;255"),
            (Color::Rgb(1, 2, 3), "38;2;1;2;3", "48;2;1;2;3"),
        ] {
            let got = style(color, color, Attrs::default());
            assert_eq!(got, format!("\x1b[0;{fg};{bg}m"));
        }
    }

    #[test]
    fn attributes() {
        let all = Attrs {
            bold: true,
            dim: true,
            italic: true,
            inverse: true,
            hidden: true,
            strikeout: true,
            underline: Some(Underline::Single),
            underline_color: Color::Default,
        };
        let got = style(Color::Default, Color::Default, all);
        assert_eq!(got, "\x1b[0;1;2;3;7;8;9;4m");
    }

    #[test]
    fn underline_colors() {
        for (underline, underline_color, codes) in [
            (Some(Underline::Curly), Color::Indexed(1), ";4:3;58:5:1"),
            (Some(Underline::Single), Color::Indexed(200), ";4;58:5:200"),
            (
                Some(Underline::Single),
                Color::Rgb(1, 2, 3),
                ";4;58:2::1:2:3",
            ),
            (Some(Underline::Single), Color::Default, ";4"),
            (None, Color::Indexed(1), ""),
        ] {
            let attrs = Attrs {
                underline,
                underline_color,
                ..Attrs::default()
            };
            let got = style(Color::Default, Color::Default, attrs);
            assert_eq!(got, format!("\x1b[0{codes}m"));
        }
    }

    #[test]
    fn underline_styles() {
        for (underline, code) in [
            (Underline::Double, "4:2"),
            (Underline::Curly, "4:3"),
            (Underline::Dotted, "4:4"),
            (Underline::Dashed, "4:5"),
        ] {
            let attrs = Attrs {
                underline: Some(underline),
                ..Attrs::default()
            };
            let got = style(Color::Default, Color::Default, attrs);
            assert_eq!(got, format!("\x1b[0;{code}m"));
        }
    }
}
