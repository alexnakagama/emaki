//! The user's `config.toml`, read when a server starts.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};

use crate::server::core::{Bindings, Command, Key, Program, Settings};
use crate::server::render::Theme;
use crate::term::{Color, Highlight};

/// Lines of history kept for each pane unless the file says otherwise.
const SCROLLBACK: usize = 10_000;

/// The most lines of history that can be asked for.
const MAX_SCROLLBACK: usize = 1_000_000;

/// The longest slide that can be asked for, in milliseconds.
const MAX_ANIMATION: u64 = 1000;

/// The terminal's first eight colours, by index. `bright-` names the next eight.
const COLORS: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

/// What the file chooses, with the defaults for what it leaves out.
#[derive(Debug, Clone)]
pub struct Config {
    pub settings: Settings,
    /// Lines of history kept for each pane.
    pub scrollback: usize,
    /// Program and arguments for new panes; `None` runs the user's shell.
    pub shell: Option<(String, Vec<String>)>,
    pub highlight: Highlight,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            settings: Settings::default(),
            scrollback: SCROLLBACK,
            shell: None,
            highlight: Highlight::default(),
        }
    }
}

/// Reads the user's file; without one, everything is the default. Errors start
/// with the file's path.
pub fn load() -> io::Result<Config> {
    match location(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    ) {
        Some(path) => read(&path, std::env::var_os("PATH").as_deref()),
        None => Ok(Config::default()),
    }
}

/// `emaki/config.toml` in `$XDG_CONFIG_HOME`, else in `$HOME/.config`.
fn location(config: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    // A relative path would name another file from another directory.
    let absolute = |value: Option<OsString>| value.map(PathBuf::from).filter(|p| p.is_absolute());
    let dir = absolute(config).or_else(|| Some(absolute(home)?.join(".config")))?;
    Some(dir.join("emaki/config.toml"))
}

/// Reads the file at `path`, looking for its shell in `search`, a `PATH`.
fn read(path: &Path, search: Option<&OsStr>) -> io::Result<Config> {
    let at = |kind, error: &dyn fmt::Display| {
        io::Error::new(kind, format!("{}: {error}", path.display()))
    };
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(at(error.kind(), &error)),
    };
    let invalid = |error: String| at(io::ErrorKind::InvalidData, &error);
    let config = parse(&text).map_err(invalid)?;
    if let Some((program, _)) = &config.shell {
        check_program(program, search).map_err(invalid)?;
    }
    Ok(config)
}

/// Checks that there is a file to run: a pane whose shell cannot start only
/// shows that it has exited.
fn check_program(program: &str, search: Option<&OsStr>) -> Result<(), String> {
    let path = Path::new(program);
    let found = if path.is_absolute() {
        path.is_file()
    } else {
        // A name with a `/` in it is not looked for on `PATH`.
        !program.is_empty()
            && !program.contains('/')
            && search
                .is_some_and(|dirs| std::env::split_paths(dirs).any(|d| d.join(path).is_file()))
    };
    if found {
        Ok(())
    } else {
        Err(format!(
            "shell `{program}` is neither an absolute path to a file nor a program on PATH"
        ))
    }
}

/// Reads the file's text. The shell is not looked for.
fn parse(text: &str) -> Result<Config, String> {
    let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
    let defaults = Config::default();
    let highlight = highlight(&file.theme, defaults.highlight);
    let theme = theme(file.accent, file.theme, defaults.settings.theme)?;
    let prefix = file.prefix.map_or(Key::Char('\x02'), |key| key.0);
    let mut changes = Vec::new();
    let mut programs = Vec::new();
    for (key, bound) in file.keys {
        match bound {
            Binding::Unbound => changes.push((key.0, None)),
            Binding::Command(command) => changes.push((key.0, Some(command))),
            Binding::Program(program) => programs.push((key.0, program)),
        }
    }
    Ok(Config {
        settings: Settings {
            bindings: Bindings::new(prefix, changes)?.with_programs(programs)?,
            resize_step: file
                .resize_step
                .map_or(defaults.settings.resize_step, |step| step.0),
            mouse: file.mouse.unwrap_or(defaults.settings.mouse),
            theme,
            status_bar: file.status_bar.unwrap_or(defaults.settings.status_bar),
            animation: file
                .animation
                .map_or(defaults.settings.animation, |time| time.0),
            bell: file.bell.unwrap_or(defaults.settings.bell),
            activity: file.activity.unwrap_or(defaults.settings.activity),
            // Not the file's to choose: the server is started with it.
            session: None,
        },
        scrollback: file.scrollback.map_or(defaults.scrollback, |lines| lines.0),
        shell: file.shell.map(|shell| (shell.0, shell.1)),
        highlight,
    })
}

/// The `[theme]` table over `defaults`. The older top-level `accent` still
/// sets the accent, but only one of the two may.
fn theme(accent: Option<ThemeColor>, table: ThemeTable, defaults: Theme) -> Result<Theme, String> {
    if accent.is_some() && table.accent.is_some() {
        return Err("both `accent` and `theme.accent` are set: keep one".into());
    }
    let pick = |chosen: Option<ThemeColor>, default| chosen.map_or(default, |color| color.0);
    Ok(Theme {
        accent: pick(accent.or(table.accent), defaults.accent),
        on_accent: pick(table.on_accent, defaults.on_accent),
        separator: pick(table.separator, defaults.separator),
        muted: pick(table.muted, defaults.muted),
        bar_text: pick(table.bar_text, defaults.bar_text),
        alert: pick(table.alert, defaults.alert),
        bar_background: pick(table.bar_background, defaults.bar_background),
    })
}

/// The `[theme]` keys for scroll mode, over `defaults`.
fn highlight(table: &ThemeTable, defaults: Highlight) -> Highlight {
    let pick = |chosen: &Option<ThemeColor>, default| chosen.as_ref().map_or(default, |c| c.0);
    Highlight {
        text: pick(&table.match_text, defaults.text),
        background: pick(&table.match_background, defaults.background),
        selection: table.selection.as_ref().map(|c| c.0).or(defaults.selection),
    }
}

/// The file as it is written. Each value checks itself, so that its error
/// points at its line.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct File {
    prefix: Option<KeyName>,
    scrollback: Option<Lines>,
    shell: Option<Shell>,
    resize_step: Option<Step>,
    mouse: Option<bool>,
    accent: Option<ThemeColor>,
    status_bar: Option<bool>,
    animation: Option<Animation>,
    bell: Option<bool>,
    activity: Option<bool>,
    #[serde(default)]
    theme: ThemeTable,
    #[serde(default)]
    keys: BTreeMap<KeyName, Binding>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct ThemeTable {
    accent: Option<ThemeColor>,
    on_accent: Option<ThemeColor>,
    separator: Option<ThemeColor>,
    muted: Option<ThemeColor>,
    bar_text: Option<ThemeColor>,
    alert: Option<ThemeColor>,
    bar_background: Option<ThemeColor>,
    match_text: Option<ThemeColor>,
    match_background: Option<ThemeColor>,
    selection: Option<ThemeColor>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct KeyName(Key);

impl<'de> Deserialize<'de> for KeyName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map(KeyName).map_err(de::Error::custom)
    }
}

/// A command's name, `none` to unbind the key, or a table such as
/// `{ open = ["lazygit"] }`, naming how to open a pane and what to run, with
/// an optional `keep`.
enum Binding {
    Unbound,
    Command(Command),
    Program(Program),
}

impl<'de> Deserialize<'de> for Binding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(BindingVisitor)
    }
}

struct BindingVisitor;

impl<'de> Visitor<'de> for BindingVisitor {
    type Value = Binding;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a command's name, or a table such as `{ open = [\"lazygit\"] }`")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Binding, E> {
        if text == "none" {
            return Ok(Binding::Unbound);
        }
        text.parse().map(Binding::Command).map_err(E::custom)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Binding, A::Error> {
        let one_opener =
            || de::Error::custom("a program takes one of `open`, `open-right` or `open-below`");
        let mut opener = None;
        let mut keep = None;
        while let Some(name) = map.next_key::<String>()? {
            if name == "keep" {
                if keep.replace(map.next_value()?).is_some() {
                    return Err(de::Error::custom("`keep` is set twice"));
                }
                continue;
            }
            let open: Command = name.parse().map_err(de::Error::custom)?;
            if !open.opens() {
                return Err(de::Error::custom(format!("`{name}` takes no program")));
            }
            if opener.is_some() {
                return Err(one_opener());
            }
            let argv: Vec<String> = map.next_value()?;
            if argv.first().is_none_or(String::is_empty) {
                return Err(de::Error::custom(format!("`{name}` needs a program")));
            }
            opener = Some((open, argv));
        }
        let (open, argv) = opener.ok_or_else(one_opener)?;
        let keep = keep.unwrap_or(false);
        Ok(Binding::Program(Program { open, argv, keep }))
    }
}

struct Lines(usize);

impl<'de> Deserialize<'de> for Lines {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let lines = usize::deserialize(deserializer)?;
        if lines > MAX_SCROLLBACK {
            return Err(de::Error::custom(format!(
                "scrollback is at most {MAX_SCROLLBACK} lines"
            )));
        }
        Ok(Lines(lines))
    }
}

struct Step(u8);

impl<'de> Deserialize<'de> for Step {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u8::deserialize(deserializer)? {
            0 => Err(de::Error::custom("resize-step is 1 to 255")),
            step => Ok(Step(step)),
        }
    }
}

/// How long a slide takes, written in milliseconds.
struct Animation(Duration);

impl<'de> Deserialize<'de> for Animation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u64::deserialize(deserializer)? {
            ms @ ..=MAX_ANIMATION => Ok(Animation(Duration::from_millis(ms))),
            _ => Err(de::Error::custom(format!(
                "animation is 0 to {MAX_ANIMATION} milliseconds"
            ))),
        }
    }
}

/// A program and its arguments.
struct Shell(String, Vec<String>);

impl<'de> Deserialize<'de> for Shell {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut words = Vec::<String>::deserialize(deserializer)?.into_iter();
        let program = words
            .next()
            .ok_or_else(|| de::Error::custom("shell needs a program"))?;
        Ok(Shell(program, words.collect()))
    }
}

/// One of the terminal's 16 colours by name, its `default`, or `#rrggbb`.
struct ThemeColor(Color);

impl<'de> Deserialize<'de> for ThemeColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        color(&text).map(ThemeColor).ok_or_else(|| {
            de::Error::custom(format!(
                "unknown colour `{text}`: use {} or their `bright-` forms, `default` or `#rrggbb`",
                COLORS.join(", ")
            ))
        })
    }
}

fn color(text: &str) -> Option<Color> {
    if text == "default" {
        return Some(Color::Default);
    }
    if let Some(hex) = text.strip_prefix('#') {
        // `from_str_radix` alone would take a sign.
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let [_, red, green, blue] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        return Some(Color::Rgb(red, green, blue));
    }
    let (name, first) = match text.strip_prefix("bright-") {
        Some(name) => (name, 8),
        None => (text, 0),
    };
    (first..)
        .zip(COLORS)
        .find(|&(_, color)| color == name)
        .map(|(index, _)| Color::Indexed(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(text: &str) -> String {
        parse(text).unwrap_err()
    }

    #[test]
    fn an_empty_file_is_the_default() {
        let config = parse("").unwrap();
        assert_eq!(config.settings, Settings::default());
        assert_eq!(config.scrollback, 10_000);
        assert_eq!(config.shell, None);
    }

    #[test]
    fn every_field_is_read() {
        let config = parse(
            r#"
            prefix = "ctrl-a"
            scrollback = 500
            shell = ["fish", "-l"]
            resize-step = 8
            mouse = false
            accent = "bright-blue"
            status-bar = false
            animation = 0
            bell = false
            activity = false
            [keys]
            n = "open"
            c = "none"
            page-down = "workspace-2"
            "#,
        )
        .unwrap();
        let changes = [
            (Key::Char('n'), Some(Command::Open)),
            (Key::Char('c'), None),
            (Key::PageDown, Some(Command::Workspace(1))),
        ];
        let expected = Settings {
            bindings: Bindings::new(Key::Char('\x01'), changes).unwrap(),
            resize_step: 8,
            mouse: false,
            theme: Theme {
                accent: Color::Indexed(12),
                ..Theme::default()
            },
            status_bar: false,
            animation: Duration::ZERO,
            bell: false,
            activity: false,
            session: None,
        };
        assert_eq!(config.settings, expected);
        assert_eq!(config.scrollback, 500);
        assert_eq!(config.shell, Some(("fish".into(), vec!["-l".into()])));
    }

    #[test]
    fn a_table_binds_a_key_to_a_program() {
        let config = parse(
            r#"
            [keys]
            g = { open = ["lazygit"] }
            c = { keep = true, open-right = ["htop", "-d", "10"] }
            t = { open = ["make"], keep = false }
            [keys.m]
            open-below = ["man", ""]
            "#,
        )
        .unwrap();
        let program = |open, argv: &[&str], keep| Program {
            open,
            argv: argv.iter().map(|word| word.to_string()).collect(),
            keep,
        };
        let bindings = config.settings.bindings;
        let expected = [
            ('g', program(Command::Open, &["lazygit"], false)),
            (
                'c',
                program(Command::OpenRight, &["htop", "-d", "10"], true),
            ),
            ('t', program(Command::Open, &["make"], false)),
            ('m', program(Command::OpenBelow, &["man", ""], false)),
        ];
        for (key, program) in expected {
            assert_eq!(bindings.program(Key::Char(key)), Some(&program), "{key}");
            assert_eq!(bindings.get(Key::Char(key)), None, "{key}");
        }
    }

    #[test]
    fn an_accent_is_a_name_default_or_hex() {
        let cases = [
            ("black", 0),
            ("green", 2),
            ("white", 7),
            ("bright-black", 8),
        ];
        for (name, index) in cases.into_iter().chain([("bright-white", 15)]) {
            let config = parse(&format!("accent = \"{name}\"")).unwrap();
            assert_eq!(
                config.settings.theme.accent,
                Color::Indexed(index),
                "{name}"
            );
        }
        let cases = [
            ("default", Color::Default),
            ("#1a2B3c", Color::Rgb(0x1a, 0x2b, 0x3c)),
        ];
        for (text, color) in cases {
            let config = parse(&format!("accent = \"{text}\"")).unwrap();
            assert_eq!(config.settings.theme.accent, color, "{text}");
        }
    }

    #[test]
    fn every_theme_key_is_read() {
        let config = parse(
            r##"
            [theme]
            accent = "red"
            on-accent = "white"
            separator = "#102030"
            muted = "bright-black"
            bar-text = "default"
            bar-background = "blue"
            alert = "bright-red"
            "##,
        )
        .unwrap();
        let expected = Theme {
            accent: Color::Indexed(1),
            on_accent: Color::Indexed(7),
            separator: Color::Rgb(0x10, 0x20, 0x30),
            muted: Color::Indexed(8),
            bar_text: Color::Default,
            bar_background: Color::Indexed(4),
            alert: Color::Indexed(9),
        };
        assert_eq!(config.settings.theme, expected);
    }

    #[test]
    fn scroll_mode_colors_come_from_the_theme() {
        assert_eq!(parse("").unwrap().highlight, Highlight::default());
        let text =
            "[theme]\nmatch-text = \"white\"\nmatch-background = \"blue\"\nselection = \"#010203\"";
        let expected = Highlight {
            text: Color::Indexed(7),
            background: Color::Indexed(4),
            selection: Some(Color::Rgb(1, 2, 3)),
        };
        assert_eq!(parse(text).unwrap().highlight, expected);
    }

    #[test]
    fn the_accent_is_set_once() {
        let error = error("accent = \"red\"\n[theme]\naccent = \"red\"");
        assert!(error.contains("`accent`"), "{error}");
        assert!(error.contains("`theme.accent`"), "{error}");
    }

    #[test]
    fn a_bad_value_reports_its_line() {
        let cases = [
            ("\n[keys]\nesc = \"open\"", 3, "unknown key `esc`"),
            ("\n[keys]\nn = \"opne\"", 3, "unknown command `opne`"),
            ("\n[keys]\nn = 1", 3, "a command's name, or a table"),
            (
                "\n[keys]\nn = { zoom = [\"a\"] }",
                3,
                "`zoom` takes no program",
            ),
            (
                "\n[keys]\nn = { opne = [\"a\"] }",
                3,
                "unknown command `opne`",
            ),
            ("\n[keys]\nn = { open = [] }", 3, "`open` needs a program"),
            (
                "\n[keys]\nn = { open = [\"\"] }",
                3,
                "`open` needs a program",
            ),
            ("\n[keys]\nn = { open = \"a\" }", 3, "expected a sequence"),
            ("\n[keys]\nn = {}", 3, "a program takes one of"),
            (
                "\n[keys]\nn = { open = [\"a\"], open-right = [\"b\"] }",
                3,
                "a program takes one of",
            ),
            ("\n[keys]\nn = { keep = true }", 3, "a program takes one of"),
            (
                "\n[keys]\nn = { open = [\"a\"], keep = true, keep = true }",
                3,
                "duplicate",
            ),
            (
                "\n[keys]\nn = { open = [\"a\"], keep = 1 }",
                3,
                "expected a boolean",
            ),
            ("\n\nscrolback = 1", 3, "unknown field `scrolback`"),
            ("\nprefix = \"alt-a\"", 2, "unknown key `alt-a`"),
            ("\nscrollback = 1000001", 2, "at most 1000000"),
            ("\nresize-step = 0", 2, "1 to 255"),
            ("\nresize-step = 256", 2, "256"),
            ("\nanimation = 1001", 2, "0 to 1000 milliseconds"),
            ("\nshell = []", 2, "needs a program"),
            ("\naccent = \"orange\"", 2, "unknown colour `orange`"),
            ("\naccent = \"bright-\"", 2, "unknown colour `bright-`"),
            ("\naccent = \"#12345\"", 2, "unknown colour `#12345`"),
            ("\naccent = \"#+12345\"", 2, "unknown colour `#+12345`"),
            ("\naccent = \"#gggggg\"", 2, "unknown colour `#gggggg`"),
            ("\n[theme]\nmuted = \"grey\"", 3, "unknown colour `grey`"),
            ("\n[theme]\nborder = \"red\"", 3, "unknown field `border`"),
            ("\ncolumn-width = 40", 2, "unknown field `column-width`"),
            ("\n[keys]\nn = \"open\"\nn = \"close\"", 4, "duplicate"),
        ];
        for (text, line, reason) in cases {
            let error = error(text);
            assert!(
                error.contains(&format!("line {line},")),
                "{text:?}: {error}"
            );
            assert!(error.contains(reason), "{text:?}: {error}");
        }
    }

    #[test]
    fn a_bad_prefix_is_refused() {
        assert!(error("prefix = \"a\"").contains("`ctrl-` key"));
        let bound = "prefix = \"ctrl-a\"\n[keys]\nctrl-a = \"open\"";
        assert!(error(bound).contains("cannot also be bound"));
        let opens = "prefix = \"ctrl-a\"\n[keys]\nctrl-a = { open = [\"a\"] }";
        assert!(error(opens).contains("cannot also be bound"));
    }

    #[test]
    fn the_file_is_under_the_config_directory() {
        let os = |text: &str| Some(OsString::from(text));
        let cases = [
            (os("/c"), os("/h"), Some("/c/emaki/config.toml")),
            (None, os("/h"), Some("/h/.config/emaki/config.toml")),
            (os(""), os("/h"), Some("/h/.config/emaki/config.toml")),
            (os("c"), os("/h"), Some("/h/.config/emaki/config.toml")),
            (os("/c"), None, Some("/c/emaki/config.toml")),
            (None, os("h"), None),
            (None, None, None),
        ];
        for (config, home, path) in cases {
            assert_eq!(location(config, home), path.map(PathBuf::from));
        }
    }

    #[test]
    fn the_shell_must_be_a_file_to_run() {
        let search = Some(OsStr::new("/nowhere:/bin"));
        assert_eq!(check_program("sh", search), Ok(()));
        assert_eq!(check_program("/bin/sh", None), Ok(()));
        for program in ["", "/bin", "/nowhere/sh", "bin/sh", "no-such-shell"] {
            let error = check_program(program, search).unwrap_err();
            assert!(error.contains(&format!("`{program}`")), "{error}");
        }
        assert!(check_program("sh", None).is_err());
    }

    #[test]
    fn errors_start_with_the_path() {
        let path = std::env::temp_dir().join(format!("emaki-config-{}", std::process::id()));
        let search = Some(OsStr::new("/bin"));
        let failure = |text: &str| {
            fs::write(&path, text).unwrap();
            read(&path, search).unwrap_err().to_string()
        };
        let start = format!("{}: ", path.display());
        for text in ["nope = 1", "shell = [\"no-such-shell\"]"] {
            let error = failure(text);
            assert!(error.starts_with(&start), "{error}");
        }

        fs::write(&path, "shell = [\"sh\"]").unwrap();
        let config = read(&path, search).unwrap();
        assert_eq!(config.shell, Some(("sh".into(), Vec::new())));

        fs::remove_file(&path).unwrap();
        assert_eq!(read(&path, search).unwrap().scrollback, 10_000);
    }
}
