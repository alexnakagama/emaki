use std::io;
use std::process::ExitCode;

use emaki::client::{self, End};
use emaki::config;
use emaki::protocol::dir::runtime_dir;
use emaki::server::daemon;
use emaki::term::{PaneOptions, Size};

const USAGE: &str = "usage: emaki [--version]";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args: Vec<_> = args.iter().map(|arg| arg.to_str()).collect();
    match args[..] {
        [] => attach(),
        [Some("--version")] => {
            println!("emaki {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        // Not in the usage: the client runs it.
        [Some("server"), Some(cols), Some(rows)] => match (cols.parse(), rows.parse()) {
            (Ok(cols), Ok(rows)) => serve(Size { cols, rows }),
            _ => usage(),
        },
        _ => usage(),
    }
}

fn attach() -> ExitCode {
    // The terminal is restored by the time this returns.
    match runtime_dir().and_then(|dir| client::run(&dir)) {
        Ok(End::Detached) => println!("[detached]"),
        Ok(End::Exited) => println!("[exited]"),
        Ok(End::Lost) => return fail(io::Error::other("lost the connection to the server")),
        Err(error) => return fail(error),
    }
    ExitCode::SUCCESS
}

fn serve(size: Size) -> ExitCode {
    // Leaves the client's terminal, so closing it does not end the session. It
    // fails only for a process group leader, which was not started by a client.
    let _ = rustix::process::setsid();
    let served = config::load().and_then(|config| {
        let options = PaneOptions {
            command: config.shell,
            cwd: None,
            env: Vec::new(),
            scrollback: config.scrollback,
            highlight: config.highlight,
        };
        daemon::run(&runtime_dir()?, options, config.settings, size)
    });
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error),
    }
}

fn fail(error: io::Error) -> ExitCode {
    eprintln!("emaki: {error}");
    ExitCode::FAILURE
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
