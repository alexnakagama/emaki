//! Draws the status bar: the session's name, workspaces and panes on the
//! left, and the mode or how to get help on the right. After the prefix, key hints take the row.

use unicode_width::UnicodeWidthChar;

use super::{Bar, BarMode, Frame, Mark, Theme};
use crate::layout::PaneId;
use crate::server::core::KeyHint;
use crate::term::{Cell, CellWidth, Color};

/// Cells between the two ends.
const GAP: &str = "  ";

/// What goes between the parts of the left end.
const DIVIDER: &str = "│";

/// Text and its colours.
#[derive(Clone)]
pub(super) struct Span {
    text: String,
    fg: Color,
    bg: Color,
    /// What a click on it goes to.
    target: Option<BarTarget>,
}

/// What an item of the bar stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarTarget {
    /// The workspace at this index, from 0.
    Workspace(usize),
    Pane(PaneId),
}

/// How much the left end says of the panes and of the named workspaces.
#[derive(Clone, Copy)]
enum Names {
    /// Numbers, and names of at most this many cells.
    Named(usize),
    Numbered,
    Left,
}

/// The left ends from the fullest to the barest: whether the session is named,
/// whether the workspaces are called so, and how much `Names` says.
const LEFT: [(bool, bool, Names); 6] = [
    (true, true, Names::Named(24)),
    (true, true, Names::Named(12)),
    (true, true, Names::Numbered),
    (true, true, Names::Left),
    (true, false, Names::Left),
    (false, false, Names::Left),
];

/// Appends the bar to `into` as one more row; its active items are filled with
/// the accent. After the prefix it holds the hints. Otherwise, a bar too wide
/// for the frame says less on the left, then goes without the right end, and is
/// cut if it still does not fit.
pub(super) fn draw_bar(bar: &Bar, theme: &Theme, into: &mut Frame) {
    let cols = usize::from(into.size.cols);
    let start = into.cells.len();
    into.cells.resize(start + cols, Cell::default());
    into.size.rows += 1;
    let row = &mut into.cells[start..];

    if bar.mode == BarMode::Prefix {
        write(&hints(&bar.hints, theme, cols), 0, row);
    } else {
        draw_ends(bar, theme, row);
    }
    // What has no colour of its own takes the bar's.
    for cell in row {
        if cell.fg == Color::Default {
            cell.fg = theme.bar_text;
        }
        if cell.bg == Color::Default {
            cell.bg = theme.bar_background;
        }
    }
}

/// What the item at column `col` of a bar `cols` wide stands for, or `None`
/// off any item and while the hints show.
pub fn bar_target(bar: &Bar, cols: u16, col: u16) -> Option<BarTarget> {
    if bar.mode == BarMode::Prefix || col >= cols {
        return None;
    }
    // Colours do not change widths.
    let (left, _) = ends(bar, &Theme::default(), usize::from(cols));
    let mut end = 0;
    for span in &left {
        end += width(std::slice::from_ref(span));
        if usize::from(col) < end {
            return span.target;
        }
    }
    None
}

/// The workspaces and panes on the left of `row`, the mode or help on the right.
fn draw_ends(bar: &Bar, theme: &Theme, row: &mut [Cell]) {
    let cols = row.len();
    let (left, right) = ends(bar, theme, cols);
    write(&left, 0, row);
    write(&right, cols - width(&right).min(cols), row);
}

/// The two ends of a bar of `cols` cells, as much of them as is shown.
fn ends(bar: &Bar, theme: &Theme, cols: usize) -> (Vec<Span>, Vec<Span>) {
    let mut right = right(bar, theme);
    let end = match width(&right) {
        0 => 0,
        end => GAP.len() + end,
    };
    let mut left = Vec::new();
    for (named, word, names) in LEFT {
        left = match &bar.session {
            Some(name) if named => session(name, theme),
            _ => Vec::new(),
        };
        // The divider has no space of its own, and neither does the word.
        if word && !left.is_empty() {
            left.push(plain(" "));
        }
        left.extend(workspaces(bar, word, names, theme));
        left.extend(panes(bar, names, theme));
        if width(&left) + end <= cols {
            break;
        }
    }
    if width(&left) + end > cols {
        right.clear();
    }
    (left, right)
}

/// An active item, filled with the accent.
fn badge(text: &str, theme: &Theme) -> Span {
    Span {
        bg: theme.accent,
        ..colored(&format!(" {text} "), theme.on_accent)
    }
}

/// A workspace or pane, filled if it is the active one. Its mark follows its
/// number, and colours it unless it is filled.
fn item(number: usize, mark: Option<Mark>, name: &str, active: bool, theme: &Theme) -> Span {
    let (sign, fg) = match mark {
        None => ("", theme.muted),
        Some(Mark::Activity) => ("*", theme.bar_text),
        Some(Mark::Bell) => ("!", theme.alert),
    };
    let space = if name.is_empty() { "" } else { " " };
    let text = format!("{number}{sign}{space}{name}");
    if active {
        badge(&text, theme)
    } else {
        colored(&format!(" {text} "), fg)
    }
}

/// `PREFIX` and as many hints as fit in `cols` cells. They are left out from
/// the end, except that the last one, how to see all keys, goes last.
fn hints(hints: &[KeyHint], theme: &Theme, cols: usize) -> Vec<Span> {
    let label = badge("PREFIX", theme);
    let Some((last, others)) = hints.split_last() else {
        return vec![label];
    };
    let row = |others: &[KeyHint]| {
        let mut spans = vec![label.clone()];
        for hint in others.iter().chain([last]) {
            spans.push(plain(GAP));
            spans.push(colored(&hint.keys, theme.accent));
            spans.push(plain(&format!(" {}", hint.what)));
        }
        spans
    };
    (0..=others.len())
        .rev()
        .map(|kept| row(&others[..kept]))
        .find(|spans| width(spans) <= cols)
        .unwrap_or_else(|| vec![label.clone()])
}

/// The session's name, and what parts it from the workspaces.
fn session(name: &str, theme: &Theme) -> Vec<Span> {
    vec![
        plain(&format!(" {name} ")),
        colored(DIVIDER, theme.separator),
    ]
}

/// The workspaces by number, from 1, with the names they were given. With
/// `word`, they are called so.
fn workspaces(bar: &Bar, word: bool, names: Names, theme: &Theme) -> Vec<Span> {
    let limit = match names {
        Names::Named(limit) => Some(limit),
        Names::Numbered | Names::Left => None,
    };
    let mut spans = Vec::new();
    if word {
        spans.push(plain("Workspace "));
    }
    for (index, workspace) in bar.workspaces.iter().enumerate() {
        let name = limit.zip(workspace.name.as_deref());
        let name = name.map(|(limit, name)| cut(name, limit));
        let name = name.unwrap_or_default();
        spans.push(Span {
            target: Some(BarTarget::Workspace(index)),
            ..item(index + 1, workspace.mark, &name, index == bar.active, theme)
        });
    }
    spans
}

/// The panes by number, from 1.
fn panes(bar: &Bar, names: Names, theme: &Theme) -> Vec<Span> {
    let limit = match names {
        Names::Named(limit) => Some(limit),
        Names::Numbered => None,
        Names::Left => return Vec::new(),
    };
    let mut spans = Vec::new();
    for (index, pane) in bar.panes.iter().enumerate() {
        let name = limit.map(|limit| cut(&pane.name, limit));
        let name = name.unwrap_or_default();
        if index == 0 {
            spans.push(colored(DIVIDER, theme.separator));
        }
        spans.push(Span {
            target: Some(BarTarget::Pane(pane.pane)),
            ..item(index + 1, pane.mark, &name, pane.focused, theme)
        });
    }
    spans
}

/// `name` in at most `limit` cells, ending in `…` if any of it is left out.
fn cut(name: &str, limit: usize) -> String {
    let widths = name.chars().filter_map(UnicodeWidthChar::width);
    if widths.sum::<usize>() <= limit {
        return name.to_string();
    }
    let mut used = 1;
    let mut kept: String = name
        .chars()
        .take_while(|ch| {
            used += ch.width().unwrap_or(0);
            used <= limit
        })
        .collect();
    kept.push('…');
    kept
}

/// The mode, or in none the keys for help, after a badge while zoomed.
fn right(bar: &Bar, theme: &Theme) -> Vec<Span> {
    let mode = |name: &str| badge(name, theme);
    let mut spans: Vec<Span> = match bar.mode {
        BarMode::Normal => bar
            .help_key
            .iter()
            .map(|key| plain(&format!("{key} help")))
            .collect(),
        // The hints take the whole row.
        BarMode::Prefix => Vec::new(),
        BarMode::Repeat => vec![mode("REPEAT"), plain("  no prefix needed")],
        BarMode::Scroll => vec![
            mode("SCROLL"),
            plain("  v select  / search  y copy  q quit"),
        ],
    };
    if bar.zoomed && bar.mode != BarMode::Prefix {
        if !spans.is_empty() {
            spans.insert(0, plain(GAP));
        }
        spans.insert(0, badge("ZOOM", theme));
    }
    spans
}

/// `text` in `fg`, on the default background.
pub(super) fn colored(text: &str, fg: Color) -> Span {
    Span {
        text: text.to_string(),
        fg,
        bg: Color::Default,
        target: None,
    }
}

pub(super) fn plain(text: &str) -> Span {
    colored(text, Color::Default)
}

pub(super) fn width(spans: &[Span]) -> usize {
    spans
        .iter()
        .flat_map(|span| span.text.chars())
        .filter_map(UnicodeWidthChar::width)
        .sum()
}

/// Writes `spans` into `row` from column `at`, as far as they fit.
pub(super) fn write(spans: &[Span], mut at: usize, row: &mut [Cell]) {
    // Where the last character went, for the marks that combine with it.
    let mut last = None;
    for Span { text, fg, bg, .. } in spans {
        for ch in text.chars() {
            // Control characters have no width and are left out.
            let Some(width) = ch.width() else {
                continue;
            };
            if width == 0 {
                if let Some(cell) = last.map(|last: usize| &mut row[last]) {
                    let mut marks = cell.zerowidth.take().map(Vec::from).unwrap_or_default();
                    marks.push(ch);
                    cell.zerowidth = Some(marks.into());
                }
                continue;
            }
            if at + width > row.len() {
                return;
            }
            row[at] = Cell {
                ch,
                fg: *fg,
                bg: *bg,
                width: if width == 2 {
                    CellWidth::Wide
                } else {
                    CellWidth::Narrow
                },
                ..Cell::default()
            };
            if width == 2 {
                row[at + 1] = Cell {
                    fg: *fg,
                    bg: *bg,
                    width: CellWidth::Spacer,
                    ..Cell::default()
                };
            }
            last = Some(at);
            at += width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::core::Bindings;
    use crate::server::render::{BarPane, BarWorkspace};
    use crate::term::Size;

    const ACCENT: Color = Color::Indexed(5);
    const MUTED: Color = Color::Indexed(6);
    const SEPARATOR: Color = Color::Indexed(7);

    fn theme() -> Theme {
        Theme {
            accent: ACCENT,
            muted: MUTED,
            separator: SEPARATOR,
            ..Theme::default()
        }
    }

    fn pane(name: &str, focused: bool) -> BarPane {
        BarPane {
            pane: PaneId(0),
            name: name.into(),
            focused,
            mark: None,
        }
    }

    fn marked(mark: Option<Mark>) -> BarWorkspace {
        BarWorkspace { name: None, mark }
    }

    fn named(name: &str) -> BarWorkspace {
        BarWorkspace {
            name: Some(name.into()),
            mark: None,
        }
    }

    /// Two workspaces and four panes, the third focused, with ids from 1.
    fn bar() -> Bar {
        let mut panes = vec![
            pane("sh", false),
            pane("nvim", false),
            pane("cargo test", true),
            pane("top", false),
        ];
        for (id, pane) in (1..).zip(&mut panes) {
            pane.pane = PaneId(id);
        }
        Bar {
            session: None,
            workspaces: vec![BarWorkspace::default(); 2],
            active: 0,
            panes,
            hints: Vec::new(),
            mode: BarMode::Normal,
            help_key: Some("ctrl-b ?".into()),
            zoomed: false,
        }
    }

    /// The bar's row below one blank row.
    fn draw(bar: &Bar, cols: u16) -> Frame {
        draw_in(&theme(), bar, cols)
    }

    fn draw_in(theme: &Theme, bar: &Bar, cols: u16) -> Frame {
        let mut frame = Frame::blank(Size { cols, rows: 1 });
        draw_bar(bar, theme, &mut frame);
        assert_eq!(frame.size, Size { cols, rows: 2 });
        assert_eq!(frame.cells.len(), 2 * usize::from(cols));
        frame.cells.drain(..usize::from(cols));
        frame
    }

    fn text(bar: &Bar, cols: u16) -> String {
        draw(bar, cols)
            .cells
            .iter()
            .filter(|cell| cell.width != CellWidth::Spacer)
            .map(|cell| cell.ch)
            .collect()
    }

    /// The characters of the row in `color`.
    fn coloured(frame: &Frame, color: Color) -> String {
        let cells = frame.cells.iter().filter(|cell| cell.fg == color);
        cells.map(|cell| cell.ch).collect()
    }

    /// The characters of the row filled with the accent.
    fn filled(frame: &Frame) -> String {
        let cells = frame.cells.iter().filter(|cell| cell.bg == ACCENT);
        cells.map(|cell| cell.ch).collect()
    }

    #[test]
    fn names_the_workspaces_the_panes_and_the_help() {
        assert_eq!(
            text(&bar(), 80),
            "Workspace  1  2 │ 1 sh  2 nvim  3 cargo test  4 top                ctrl-b ? help"
        );
        let frame = draw(&bar(), 80);
        assert_eq!(filled(&frame), " 1  3 cargo test ");
        assert_eq!(coloured(&frame, theme().on_accent), filled(&frame));
        assert_eq!(coloured(&frame, MUTED), " 2  1 sh  2 nvim  4 top ");
        assert_eq!(coloured(&frame, SEPARATOR), "│");
    }

    #[test]
    fn marks_follow_the_numbers_in_every_narrow_form() {
        let mut marked = Bar {
            workspaces: [None, Some(Mark::Bell), Some(Mark::Activity)]
                .map(marked)
                .into(),
            ..bar()
        };
        marked.panes[0].mark = Some(Mark::Activity);
        marked.panes[1].mark = Some(Mark::Bell);
        assert_eq!(
            text(&marked, 80).trim_end(),
            "Workspace  1  2!  3* │ 1* sh  2! nvim  3 cargo test  4 top         ctrl-b ? help"
        );
        let numbered = text(&marked, 60);
        assert!(numbered.starts_with("Workspace  1  2!  3* │ 1*  2!  3  4 "));
        assert!(text(&marked, 30).starts_with(" 1  2!  3* "));

        let theme = Theme {
            bar_text: Color::Indexed(1),
            alert: Color::Indexed(4),
            ..theme()
        };
        let frame = draw_in(&theme, &marked, 80);
        assert_eq!(coloured(&frame, theme.alert), " 2!  2! nvim ");
        assert!(coloured(&frame, MUTED).contains(" 4 top "));
        assert!(!coloured(&frame, MUTED).contains('*'));
    }

    #[test]
    fn an_active_item_keeps_its_mark_and_its_badge() {
        let mut marked = Bar {
            workspaces: vec![marked(Some(Mark::Bell))],
            ..bar()
        };
        marked.panes[2].mark = Some(Mark::Activity);
        let frame = draw(&marked, 80);
        assert_eq!(filled(&frame), " 1!  3* cargo test ");
        assert_eq!(coloured(&frame, theme().on_accent), filled(&frame));
    }

    #[test]
    fn the_bar_colours_reach_every_cell_without_its_own() {
        let theme = Theme {
            bar_text: Color::Indexed(3),
            bar_background: Color::Indexed(4),
            ..theme()
        };
        let prefix = Bar {
            mode: BarMode::Prefix,
            hints: Bindings::default().hints(),
            ..bar()
        };
        for bar in [bar(), prefix] {
            let cells = draw_in(&theme, &bar, 80).cells;
            assert!(cells.iter().all(|cell| cell.fg != Color::Default));
            let filled = |bg| cells.iter().any(|cell| cell.bg == bg);
            assert!(filled(theme.bar_background) && filled(ACCENT));
            assert!(!filled(Color::Default));
            let last = &cells[79];
            assert_eq!(last.bg, theme.bar_background);
        }
    }

    #[test]
    fn names_the_mode() {
        for (mode, right) in [
            (BarMode::Repeat, " REPEAT   no prefix needed"),
            (
                BarMode::Scroll,
                " SCROLL   v select  / search  y copy  q quit",
            ),
        ] {
            let got = text(&Bar { mode, ..bar() }, 100);
            assert!(got.ends_with(&format!("  {right}")), "{got}");
        }
        let unbound = Bar {
            help_key: None,
            panes: Vec::new(),
            ..bar()
        };
        assert_eq!(text(&unbound, 20), "Workspace  1  2     ");
    }

    #[test]
    fn a_zoom_shows_before_the_mode_or_help() {
        let zoomed = Bar {
            zoomed: true,
            ..bar()
        };
        let got = text(&zoomed, 80);
        assert!(got.ends_with("  ZOOM   ctrl-b ? help"), "{got}");
        assert_eq!(filled(&draw(&zoomed, 80)), " 1  3 cargo test  ZOOM ");
        for (mode, right) in [
            (BarMode::Repeat, " ZOOM    REPEAT   no prefix needed"),
            (BarMode::Scroll, " ZOOM    SCROLL   v select"),
        ] {
            let got = text(
                &Bar {
                    mode,
                    ..zoomed.clone()
                },
                100,
            );
            assert!(got.contains(right), "{got}");
        }
        let unbound = Bar {
            help_key: None,
            panes: Vec::new(),
            ..zoomed.clone()
        };
        assert!(text(&unbound, 30).ends_with("   ZOOM "));
        // It goes with the rest of the right end.
        assert_eq!(text(&zoomed, 20), " 1  2               ");

        let prefix = Bar {
            mode: BarMode::Prefix,
            hints: Bindings::default().hints(),
            ..zoomed
        };
        assert!(!text(&prefix, 80).contains("ZOOM"));
    }

    #[test]
    fn the_prefix_fills_the_row_with_hints() {
        let prefix = Bar {
            mode: BarMode::Prefix,
            hints: Bindings::default().hints(),
            ..bar()
        };
        let got = text(&prefix, 80);
        assert_eq!(
            got.trim_end(),
            " PREFIX   c new  s v split  x close  h j k l focus  z zoom  [ scroll  ? all keys"
        );
        let frame = draw(&prefix, 80);
        assert_eq!(filled(&frame), " PREFIX ");
        assert_eq!(coloured(&frame, ACCENT), "cs vxh j k lz[?");

        let at = |cols| text(&prefix, cols).trim_end().to_string();
        assert_eq!(at(39), " PREFIX   c new  s v split  ? all keys");
        assert_eq!(at(20), " PREFIX   ? all keys");
        assert_eq!(at(19), " PREFIX");
        assert_eq!(at(3), " PR");
        assert_eq!(at(0), "");

        let unbound = Bar {
            hints: Vec::new(),
            ..prefix
        };
        assert_eq!(text(&unbound, 8), " PREFIX ");
    }

    #[test]
    fn long_names_are_cut() {
        assert_eq!(cut("abcd", 4), "abcd");
        assert_eq!(cut("abcde", 4), "abc…");
        assert_eq!(cut("漢漢漢", 4), "漢…");
        assert_eq!(cut("abe\u{301}fg", 4), "abe\u{301}…");

        let long = Bar {
            workspaces: vec![BarWorkspace::default()],
            panes: vec![pane(&"x".repeat(30), true)],
            help_key: None,
            ..bar()
        };
        let got = text(&long, 60);
        assert_eq!(
            got.trim_end(),
            format!("Workspace  1 │ 1 {}…", "x".repeat(23))
        );
        let got = text(&long, 40);
        assert_eq!(
            got.trim_end(),
            format!("Workspace  1 │ 1 {}…", "x".repeat(11))
        );
    }

    #[test]
    fn a_narrow_bar_says_less_and_then_drops_the_right_end() {
        let at = |cols| text(&bar(), cols);
        assert_eq!(
            at(67),
            "Workspace  1  2 │ 1 sh  2 nvim  3 cargo test  4 top   ctrl-b ? help"
        );
        // These names are under twelve cells, so they go all at once.
        assert_eq!(
            at(66),
            "Workspace  1  2 │ 1  2  3  4                         ctrl-b ? help"
        );
        assert_eq!(at(44), "Workspace  1  2 │ 1  2  3  4   ctrl-b ? help");
        assert_eq!(at(43), "Workspace  1  2               ctrl-b ? help");
        assert_eq!(at(31), "Workspace  1  2   ctrl-b ? help");
        assert_eq!(at(30), " 1  2            ctrl-b ? help");
        assert_eq!(at(21), " 1  2   ctrl-b ? help");
        assert_eq!(at(20), " 1  2               ");
        assert_eq!(at(2), " 1");
        assert_eq!(at(0), "");
    }

    #[test]
    fn the_session_comes_first_and_is_the_last_to_go() {
        let work = Bar {
            session: Some("work".into()),
            ..bar()
        };
        let at = |cols| text(&work, cols);
        assert_eq!(
            at(80),
            " work │ Workspace  1  2 │ 1 sh  2 nvim  3 cargo test  4 top        ctrl-b ? help"
        );
        assert_eq!(coloured(&draw(&work, 80), SEPARATOR), "││");
        assert_eq!(at(39), " work │ Workspace  1  2   ctrl-b ? help");
        assert_eq!(at(28), " work │ 1  2   ctrl-b ? help");
        // The name goes before the help does.
        let narrower = at(27);
        assert!(narrower.starts_with(" 1  2 ") && narrower.ends_with("ctrl-b ? help"));
        assert!(!narrower.contains("work"), "{narrower}");

        let prefix = Bar {
            mode: BarMode::Prefix,
            hints: Bindings::default().hints(),
            ..work
        };
        assert!(text(&prefix, 80).starts_with(" PREFIX "));
        assert!(!text(&prefix, 80).contains("work"));
    }

    #[test]
    fn a_named_workspace_shows_beside_an_unnamed_one() {
        let bar = Bar {
            workspaces: vec![named("web"), BarWorkspace::default()],
            ..bar()
        };
        assert_eq!(
            text(&bar, 80).trim_end(),
            "Workspace  1 web  2 │ 1 sh  2 nvim  3 cargo test  4 top            ctrl-b ? help"
        );
        assert_eq!(filled(&draw(&bar, 80)), " 1 web  3 cargo test ");
    }

    #[test]
    fn a_workspace_name_is_cut_and_dropped_with_the_pane_names() {
        let long = Bar {
            workspaces: vec![named(&"w".repeat(30))],
            panes: vec![pane("sh", true)],
            help_key: None,
            ..bar()
        };
        let at = |cols| text(&long, cols).trim_end().to_string();
        let name = |kept| format!("{}…", "w".repeat(kept));
        assert_eq!(at(60), format!("Workspace  1 {} │ 1 sh", name(23)));
        assert_eq!(at(40), format!("Workspace  1 {} │ 1 sh", name(11)));
        assert_eq!(at(20), "Workspace  1 │ 1");
    }

    #[test]
    fn a_named_workspace_is_clicked_on_all_of_its_text() {
        let bar = Bar {
            workspaces: vec![named("web"), BarWorkspace::default()],
            panes: Vec::new(),
            ..bar()
        };
        // "Workspace  1 web  2 "
        assert_eq!(
            targets(&bar, 80),
            [(10, 16, workspace(0)), (17, 19, workspace(1))]
        );
    }

    #[test]
    fn a_background_covers_both_cells_of_a_wide_character() {
        let span = Span {
            bg: ACCENT,
            ..plain("漢")
        };
        let mut row = vec![Cell::default(); 3];
        write(&[span], 0, &mut row);
        let filled: Vec<bool> = row.iter().map(|cell| cell.bg == ACCENT).collect();
        assert_eq!(filled, [true, true, false]);
    }

    #[test]
    fn wide_and_combining_characters_take_their_cells() {
        let wide = Bar {
            workspaces: vec![BarWorkspace::default()],
            panes: vec![pane("漢e\u{301}", true)],
            help_key: None,
            ..bar()
        };
        let frame = draw(&wide, 22);
        assert_eq!(text(&wide, 22), "Workspace  1 │ 1 漢e  ");
        assert_eq!(frame.cells[17].width, CellWidth::Wide);
        assert_eq!(frame.cells[18].width, CellWidth::Spacer);
        assert_eq!(frame.cells[19].zerowidth.as_deref(), Some(&['\u{301}'][..]));
    }

    /// Each run of columns that stands for something, as its first and last.
    fn targets(bar: &Bar, cols: u16) -> Vec<(u16, u16, BarTarget)> {
        let mut runs: Vec<(u16, u16, BarTarget)> = Vec::new();
        for col in 0..cols {
            let Some(target) = bar_target(bar, cols, col) else {
                continue;
            };
            match runs.last_mut() {
                Some((_, last, of)) if *of == target && *last + 1 == col => *last = col,
                _ => runs.push((col, col, target)),
            }
        }
        runs
    }

    const fn workspace(at: usize) -> BarTarget {
        BarTarget::Workspace(at)
    }

    const fn at_pane(id: u64) -> BarTarget {
        BarTarget::Pane(PaneId(id))
    }

    #[test]
    fn an_item_is_clicked_on_its_text_and_the_space_on_each_side() {
        // "Workspace  1  2 │ 1 sh  2 nvim  3 cargo test  4 top   ctrl-b ? help"
        assert_eq!(
            targets(&bar(), 80),
            [
                (10, 12, workspace(0)),
                (13, 15, workspace(1)),
                (17, 22, at_pane(1)),
                (23, 30, at_pane(2)),
                (31, 44, at_pane(3)),
                (45, 51, at_pane(4)),
            ]
        );
    }

    #[test]
    fn targets_follow_every_narrow_form() {
        let long = Bar {
            workspaces: vec![BarWorkspace::default()],
            panes: vec![pane(&"x".repeat(30), true)],
            help_key: None,
            ..bar()
        };
        let one = (10, 12, workspace(0));
        // Names of 24 cells, then of 12.
        assert_eq!(targets(&long, 60), [one, (14, 41, at_pane(0))]);
        assert_eq!(targets(&long, 40), [one, (14, 29, at_pane(0))]);
        // Numbers only.
        assert_eq!(
            targets(&bar(), 66),
            [
                (10, 12, workspace(0)),
                (13, 15, workspace(1)),
                (17, 19, at_pane(1)),
                (20, 22, at_pane(2)),
                (23, 25, at_pane(3)),
                (26, 28, at_pane(4)),
            ]
        );
        // No panes, then no word.
        let workspaces = [(10, 12, workspace(0)), (13, 15, workspace(1))];
        assert_eq!(targets(&bar(), 43), workspaces);
        let bare = [(0, 2, workspace(0)), (3, 5, workspace(1))];
        assert_eq!(targets(&bar(), 30), bare);
        // Cut off.
        assert_eq!(targets(&bar(), 2), [(0, 1, workspace(0))]);
        assert_eq!(targets(&bar(), 0), []);
    }

    #[test]
    fn a_wide_character_counts_both_its_cells() {
        let wide = Bar {
            workspaces: vec![BarWorkspace::default()],
            panes: vec![
                pane("漢字", true),
                BarPane {
                    pane: PaneId(1),
                    ..pane("sh", false)
                },
            ],
            help_key: None,
            ..bar()
        };
        assert_eq!(
            targets(&wide, 40),
            [
                (10, 12, workspace(0)),
                (14, 21, at_pane(0)),
                (22, 27, at_pane(1)),
            ]
        );
    }

    #[test]
    fn a_named_session_is_no_target_and_moves_the_rest() {
        let work = Bar {
            session: Some("work".into()),
            ..bar()
        };
        assert_eq!(targets(&work, 80)[0], (18, 20, workspace(0)));
        assert_eq!(targets(&work, 28)[0], (7, 9, workspace(0)));
    }

    #[test]
    fn the_right_end_and_past_the_bar_are_no_target() {
        let zoomed = Bar {
            zoomed: true,
            ..bar()
        };
        for col in 52..80 {
            assert_eq!(bar_target(&zoomed, 80, col), None, "{col}");
        }
        assert_eq!(bar_target(&bar(), 11, 11), None);
    }

    #[test]
    fn hints_are_no_target() {
        let prefix = Bar {
            mode: BarMode::Prefix,
            hints: Bindings::default().hints(),
            ..bar()
        };
        assert_eq!(targets(&prefix, 80), []);
    }
}
