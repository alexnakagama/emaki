use std::io::{self, Write};
use std::process::ExitCode;

use emaki::client::{self, End, control};
use emaki::config;
use emaki::protocol::Launch;
use emaki::protocol::dir::{runtime_dir, session_dir};
use emaki::protocol::name::Name;
use emaki::server::core::Settings;
use emaki::server::daemon;
use emaki::term::{PaneOptions, Size};

const USAGE: &str = "usage: emaki [-d | --detach-others] [<session>]
       emaki run [--keep] <session> <command> [-- <program> [<arg>...]]
       emaki ls | kill <session> | --version";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args: Vec<_> = args.iter().map(|arg| arg.to_str()).collect();
    match args[..] {
        [] => attach(&Name::default(), false),
        [Some("-d" | "--detach-others")] => attach(&Name::default(), true),
        [Some("-d" | "--detach-others"), Some(name)] => named(name, |name| attach(name, true)),
        [Some("--version")] => {
            println!("emaki {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        // Not in the usage: the client runs it.
        [Some("server"), Some(name), Some(cols), Some(rows)] => {
            match (name.parse(), cols.parse(), rows.parse()) {
                (Ok(name), Ok(cols), Ok(rows)) => serve(&name, Size { cols, rows }),
                _ => usage(),
            }
        }
        [Some("ls")] => list(),
        [Some("kill"), Some(name)] => named(name, kill),
        [Some("kill")] => usage(),
        [Some("run"), Some("--keep"), ref rest @ ..] => run_args(rest, true),
        [Some("run"), ref rest @ ..] => run_args(rest, false),
        [Some(name)] => named(name, |name| attach(name, false)),
        _ => usage(),
    }
}

/// Reads what follows `run` and its `--keep`, which needs a program to keep.
fn run_args(args: &[Option<&str>], keep: bool) -> ExitCode {
    match *args {
        [Some(name), Some(command)] if !keep => named(name, |name| run(name, command, &[], false)),
        [Some(name), Some(command), Some("--"), ref argv @ ..] if !argv.is_empty() => {
            match argv.iter().copied().collect::<Option<Vec<_>>>() {
                Some(argv) => named(name, |name| run(name, command, &argv, keep)),
                None => usage(),
            }
        }
        _ => usage(),
    }
}

/// Runs `command` on the session called `name`, if that is a valid name.
fn named(name: &str, command: impl FnOnce(&Name) -> ExitCode) -> ExitCode {
    match name.parse() {
        Ok(name) => command(&name),
        Err(error) => {
            eprintln!("emaki: {error}");
            ExitCode::from(2)
        }
    }
}

fn list() -> ExitCode {
    let listed = runtime_dir().and_then(|dir| {
        let mut out = io::stdout().lock();
        control::list(&dir)?
            .iter()
            .try_for_each(|name| writeln!(out, "{name}"))
    });
    match listed {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error),
    }
}

fn kill(name: &Name) -> ExitCode {
    match runtime_dir().and_then(|dir| control::kill(&dir, name)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error),
    }
}

/// Has the session run `command`, giving it the program in `argv`, if any, to
/// start here. `keep` leaves its pane once it has ended.
fn run(name: &Name, command: &str, argv: &[&str], keep: bool) -> ExitCode {
    let ran = runtime_dir().and_then(|dir| {
        let launch = if argv.is_empty() {
            None
        } else {
            Some(Launch {
                argv: argv.iter().map(|&arg| arg.to_owned()).collect(),
                cwd: std::env::current_dir()?,
                keep,
            })
        };
        control::run(&dir, name, command.to_owned(), launch)
    });
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error),
    }
}

/// `takeover` detaches the clients already there.
fn attach(name: &Name, takeover: bool) -> ExitCode {
    // The terminal is restored by the time this returns.
    match session_dir(name).and_then(|dir| client::run(&dir, name, takeover)) {
        Ok(End::Detached) => println!("{}", ending("detached", name)),
        Ok(End::Exited) => println!("{}", ending("exited", name)),
        Ok(End::Lost) => return fail(io::Error::other("lost the connection to the server")),
        Err(error) => return fail(error),
    }
    ExitCode::SUCCESS
}

/// What is printed once the client leaves. It names any session but the default.
fn ending(how: &str, name: &Name) -> String {
    if name.is_default() {
        format!("[{how}]")
    } else {
        format!("[{how}: {name}]")
    }
}

fn serve(name: &Name, size: Size) -> ExitCode {
    // Leaves the client's terminal, so closing it does not end the session. It
    // fails only for a process group leader, which was not started by a client.
    let _ = rustix::process::setsid();
    let served = load().and_then(|(options, mut settings)| {
        settings.session = (!name.is_default()).then(|| name.to_string());
        daemon::run(&session_dir(name)?, options, settings, size, load)
    });
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error),
    }
}

/// Reads `config.toml`, when the server starts and at each reload. The session's
/// name is not in it.
fn load() -> io::Result<(PaneOptions, Settings)> {
    let config = config::load()?;
    let options = PaneOptions {
        command: config.shell,
        cwd: None,
        env: Vec::new(),
        scrollback: config.scrollback,
        highlight: config.highlight,
    };
    Ok((options, config.settings))
}

fn fail(error: io::Error) -> ExitCode {
    eprintln!("emaki: {error}");
    ExitCode::FAILURE
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
