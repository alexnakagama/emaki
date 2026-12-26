//! Runs the session on real threads. The core thread applies events to the
//! [`State`] and carries out its effects; it never locks a terminal, which is
//! left to the render thread.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::layout::PaneId;
use crate::server::core::{Effect, Event, Settings, State, update};
use crate::server::render::{self, ClientId, RenderMsg, ToClient};
use crate::term::{self, MouseModes, PaneEvent, PaneInput, PaneOptions, Size};

/// What the core thread is told.
enum CoreMsg {
    Attach(ClientId, Size, Sender<ToClient>),
    Input(ClientId, Vec<u8>),
    Resize(ClientId, Size),
    Detach(ClientId),
    PaneExited(PaneId),
    PaneMouse(PaneId, MouseModes),
    PaneTitle(PaneId, Option<String>),
    PaneBell(PaneId),
    PaneActivity(PaneId),
    Shutdown,
}

/// A running session. Dropping it ends the session.
pub struct Server {
    core: Sender<CoreMsg>,
    render: Sender<RenderMsg>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    /// The id of the next client to attach.
    next_client: AtomicU64,
}

impl Server {
    /// Attaches a client whose terminal has `size`, replacing the one before.
    /// Once the session has ended, the client has nothing to receive.
    pub fn attach(&self, size: Size) -> Client {
        let id = ClientId(self.next_client.fetch_add(1, Ordering::Relaxed));
        let (sender, messages) = channel();
        // Fails only if the session has ended, which drops the sender.
        let _ = self.core.send(CoreMsg::Attach(id, size, sender));
        Client {
            input: ClientInput {
                id,
                core: self.core.clone(),
                render: self.render.clone(),
            },
            messages,
        }
    }

    /// Ends the session. An attached client is told that it has exited.
    pub fn end(&self) {
        // Fails only if the session has ended.
        let _ = self.core.send(CoreMsg::Shutdown);
    }

    /// Blocks until the session ends.
    pub fn wait(&self) {
        // Held while joining, so that every caller blocks until the end.
        let mut threads = self.threads.lock().unwrap_or_else(PoisonError::into_inner);
        for thread in threads.drain(..) {
            // A panic has already been reported by the thread itself.
            let _ = thread.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.end();
    }
}

/// One client of the session. Dropping it detaches.
pub struct Client {
    input: ClientInput,
    messages: Receiver<ToClient>,
}

impl Client {
    /// Sends bytes read from the client's terminal.
    pub fn input(&self, bytes: Vec<u8>) {
        self.input.input(bytes);
    }

    /// Tells the session that the client's terminal has this size now.
    pub fn resize(&self, size: Size) {
        self.input.resize(size);
    }

    /// Says that the last frame was written, so the next one can be sent.
    pub fn ack(&self) {
        self.input.ack();
    }

    /// Waits for what the session sends next. It is disconnected after
    /// [`ToClient::Detached`] or [`ToClient::Exited`].
    pub fn recv_timeout(&self, timeout: Duration) -> Result<ToClient, RecvTimeoutError> {
        self.messages.recv_timeout(timeout)
    }

    /// Separates sending from receiving, for one thread each. The client is
    /// detached when the [`ClientInput`] is dropped.
    pub fn split(self) -> (ClientInput, Receiver<ToClient>) {
        (self.input, self.messages)
    }
}

/// The sending half of a [`Client`]. Dropping it detaches.
pub struct ClientInput {
    id: ClientId,
    core: Sender<CoreMsg>,
    render: Sender<RenderMsg>,
}

// Sends fail only once the session has ended, which the receiving half reports.
impl ClientInput {
    /// Sends bytes read from the client's terminal.
    pub fn input(&self, bytes: Vec<u8>) {
        let _ = self.core.send(CoreMsg::Input(self.id, bytes));
    }

    /// Tells the session that the client's terminal has this size now.
    pub fn resize(&self, size: Size) {
        let _ = self.core.send(CoreMsg::Resize(self.id, size));
    }

    /// Says that the last frame was written, so the next one can be sent.
    pub fn ack(&self) {
        let _ = self.render.send(RenderMsg::Ack(self.id));
    }
}

impl Drop for ClientInput {
    fn drop(&mut self) {
        let _ = self.core.send(CoreMsg::Detach(self.id));
    }
}

/// Starts a session with one pane in a view of `size`, set up by `settings`.
/// Every pane is started with `options`.
pub fn start(options: PaneOptions, settings: Settings, size: Size) -> io::Result<Server> {
    let (core, messages) = channel();
    let (render, render_messages) = channel();
    let (mouse, theme, animation) = (settings.mouse, settings.theme, settings.animation);
    let render_thread = thread::Builder::new()
        .name("render".into())
        .spawn(move || render::run(render_messages, mouse, theme, animation))?;
    let (state, effects) = State::new(size, settings);
    let session = Core {
        options,
        state,
        panes: HashMap::new(),
        client: None,
        core: core.clone(),
        render: render.clone(),
    };
    let core_thread = thread::Builder::new()
        .name("core".into())
        .spawn(move || session.run(effects, messages))?;
    Ok(Server {
        core,
        render,
        threads: Mutex::new(vec![core_thread, render_thread]),
        next_client: AtomicU64::new(0),
    })
}

/// The session has ended, or nothing can be drawn any more.
struct Stop;

struct Core {
    options: PaneOptions,
    state: State,
    panes: HashMap<PaneId, PaneInput>,
    client: Option<ClientId>,
    /// Given to the panes, to report their exit.
    core: Sender<CoreMsg>,
    render: Sender<RenderMsg>,
}

impl Core {
    /// Carries out the effects that start the session, then handles messages
    /// until it ends.
    fn run(mut self, effects: Vec<Effect>, messages: Receiver<CoreMsg>) {
        if self.carry_out(effects).is_err() {
            return;
        }
        for message in messages {
            if self.handle(message).is_err() {
                return;
            }
        }
    }

    fn handle(&mut self, message: CoreMsg) -> Result<(), Stop> {
        match message {
            CoreMsg::Attach(id, size, sender) => {
                // Resized first, so the client's first frame has its size.
                self.apply(Event::Attach(size))?;
                self.client = Some(id);
                self.render(RenderMsg::Attach(id, sender))
            }
            CoreMsg::Input(id, bytes) if self.client == Some(id) => self.apply(Event::Input(bytes)),
            CoreMsg::Resize(id, size) if self.client == Some(id) => self.apply(Event::Resize(size)),
            CoreMsg::Detach(id) if self.client == Some(id) => self.detach(),
            // Late messages from a client that was replaced or let go.
            CoreMsg::Input(..) | CoreMsg::Resize(..) | CoreMsg::Detach(_) => Ok(()),
            CoreMsg::PaneExited(pane) => {
                self.apply(Event::PaneExited(pane))?;
                // No `Close` effect follows a pane that ended by itself.
                self.close(pane)
            }
            CoreMsg::PaneMouse(pane, modes) => self.apply(Event::PaneMouse(pane, modes)),
            CoreMsg::PaneTitle(pane, title) => self.apply(Event::PaneTitle(pane, title)),
            CoreMsg::PaneBell(pane) => {
                // Before it is handled, so that a later bell is not lost.
                if let Some(input) = self.panes.get(&pane) {
                    input.heard();
                }
                self.apply(Event::PaneBell(pane))
            }
            CoreMsg::PaneActivity(pane) => self.apply(Event::PaneActivity(pane)),
            CoreMsg::Shutdown => Err(Stop),
        }
    }

    fn apply(&mut self, event: Event) -> Result<(), Stop> {
        let effects = update(&mut self.state, event);
        self.carry_out(effects)
    }

    fn carry_out(&mut self, effects: Vec<Effect>) -> Result<(), Stop> {
        for effect in effects {
            match effect {
                Effect::Spawn { pane, size, from } => self.spawn(pane, size, from)?,
                Effect::Write { pane, bytes } => {
                    if let Some(input) = self.panes.get(&pane) {
                        input.write(bytes);
                    }
                }
                Effect::Paste { pane, part } => {
                    if let Some(input) = self.panes.get_mut(&pane) {
                        input.paste(part);
                    }
                }
                Effect::Resize { pane, size } => self.render(RenderMsg::Resize(pane, size))?,
                Effect::Close(pane) => self.close(pane)?,
                Effect::Scroll { pane, scroll } => {
                    self.render(RenderMsg::Scroll(pane, scroll))?;
                }
                Effect::Search { pane, text } => {
                    self.render(RenderMsg::Search(pane, text))?;
                }
                Effect::Bell => self.render(RenderMsg::Bell)?,
                Effect::Watch(pane) => {
                    if let Some(input) = self.panes.get(&pane) {
                        input.watch();
                    }
                }
                Effect::Draw(scene) => self.render(RenderMsg::Scene(Box::new(scene)))?,
                Effect::Detach => self.detach()?,
                Effect::Exit => return Err(Stop),
            }
        }
        Ok(())
    }

    fn spawn(&mut self, pane: PaneId, size: Size, from: Option<PaneId>) -> Result<(), Stop> {
        let core = self.core.clone();
        let render = self.render.clone();
        let on_event = move |event| match event {
            // Sends fail only once the session is ending.
            PaneEvent::Dirty => _ = render.send(RenderMsg::Dirty(pane)),
            PaneEvent::Exited(_) => _ = core.send(CoreMsg::PaneExited(pane)),
            PaneEvent::Copy(text) => _ = render.send(RenderMsg::Copy(text)),
            PaneEvent::Mouse(modes) => _ = core.send(CoreMsg::PaneMouse(pane, modes)),
            PaneEvent::Title(title) => _ = core.send(CoreMsg::PaneTitle(pane, title)),
            PaneEvent::Bell => _ = core.send(CoreMsg::PaneBell(pane)),
            PaneEvent::Activity => _ = core.send(CoreMsg::PaneActivity(pane)),
        };
        let mut options = self.options.clone();
        if let Some(cwd) = from.and_then(|from| self.panes.get(&from)?.cwd()) {
            options.cwd = Some(cwd);
        }
        match term::spawn(options, size, on_event) {
            Ok((input, screen)) => {
                self.panes.insert(pane, input);
                self.render(RenderMsg::Open(pane, Box::new(screen)))
            }
            Err(_) => {
                // Queued, so the other effects are carried out first. It
                // cannot fail: this thread holds the receiver.
                let _ = self.core.send(CoreMsg::PaneExited(pane));
                Ok(())
            }
        }
    }

    /// Drops both handles of a pane.
    fn close(&mut self, pane: PaneId) -> Result<(), Stop> {
        self.panes.remove(&pane);
        self.render(RenderMsg::Close(pane))
    }

    fn detach(&mut self) -> Result<(), Stop> {
        match self.client.take() {
            Some(id) => self.render(RenderMsg::Detach(id)),
            None => Ok(()),
        }
    }

    fn render(&self, message: RenderMsg) -> Result<(), Stop> {
        self.render.send(message).map_err(|_| Stop)
    }
}

impl Drop for Core {
    /// Ends the render thread however the core ends, by a panic too: others
    /// also send to it, so it would not notice by itself.
    fn drop(&mut self) {
        // Fails only if the render thread has ended already.
        let _ = self.render.send(RenderMsg::Exit);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::term::testing::Host;

    /// The defaults without the status bar, so panes are as tall as the view.
    fn settings() -> Settings {
        Settings {
            status_bar: false,
            ..Settings::default()
        }
    }

    const TIMEOUT: Duration = Duration::from_secs(10);
    const VIEW: Size = Size { cols: 80, rows: 24 };

    fn options(program: &str, args: &[&str]) -> PaneOptions {
        PaneOptions {
            command: Some((program.into(), args.iter().map(|&arg| arg.into()).collect())),
            cwd: None,
            env: Vec::new(),
            scrollback: 100,
            highlight: Default::default(),
        }
    }

    /// Fails the test if the session does not end.
    fn wait(server: Server) {
        let (done, ended) = channel();
        thread::spawn(move || {
            server.wait();
            let _ = done.send(());
        });
        ended.recv_timeout(TIMEOUT).expect("the session goes on");
    }

    /// A client and the terminal showing what it is sent.
    struct Term {
        client: Client,
        host: Host,
    }

    impl Term {
        fn attach(server: &Server) -> Self {
            Self {
                client: server.attach(VIEW),
                host: Host::new(VIEW),
            }
        }

        fn text(&mut self) -> String {
            let snapshot = self.host.snapshot();
            snapshot
                .cells
                .chunks(snapshot.size.cols.into())
                .map(|row| row.iter().map(|cell| cell.ch).chain(['\n']))
                .flat_map(|row| row.collect::<Vec<_>>())
                .collect()
        }

        /// Shows frames until the screen satisfies `done`.
        fn wait_until(&mut self, done: impl Fn(&str) -> bool) {
            let deadline = Instant::now() + TIMEOUT;
            while !done(&self.text()) {
                let left = deadline.saturating_duration_since(Instant::now());
                match self.client.recv_timeout(left) {
                    Ok(ToClient::Frame(bytes)) => {
                        self.host.feed(&bytes);
                        self.client.ack();
                    }
                    other => panic!("{other:?} with the screen:\n{}", self.text()),
                }
            }
        }

        fn wait_for(&mut self, wanted: &str) {
            self.wait_until(|text| text.contains(wanted));
        }

        /// Skips the frames still on their way and returns what follows them.
        fn last_message(&self) -> ToClient {
            loop {
                match self.client.recv_timeout(TIMEOUT).expect("no message") {
                    ToClient::Frame(_) => self.client.ack(),
                    last => return last,
                }
            }
        }
    }

    /// A session whose panes answer each line, and flood when told to.
    fn answering() -> (Server, Term) {
        let script = "echo ready
            while read line; do
                case $line in
                    flood) exec yes flooding ;;
                    *) echo got:$line ;;
                esac
            done";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("ready");
        (server, term)
    }

    #[test]
    fn typed_text_reaches_the_program() {
        let (_server, mut term) = answering();
        term.client.input(b"hello\r".to_vec());
        term.wait_for("got:hello");
    }

    #[test]
    fn the_prefix_opens_a_second_column() {
        let (_server, mut term) = answering();
        term.client.input(b"\x02c".to_vec());
        term.wait_until(|text| text.matches("ready").count() == 2);
    }

    #[test]
    fn a_stack_takes_input_and_survives_closing_a_pane() {
        let (_server, mut term) = answering();
        term.client.input(b"\x02v".to_vec());
        term.wait_until(|text| text.matches("ready").count() == 2);

        term.client.input(b"\x02k".to_vec());
        // Not a bound key, which would repeat the focus command instead.
        term.client.input(b"upper\r".to_vec());
        term.wait_for("got:upper");
        let screen = term.text();
        let divider = screen.find('─').expect("no divider");
        assert!(screen.find("got:upper").unwrap() < divider, "{screen}");

        term.client.input(b"\x02x".to_vec());
        term.wait_until(|text| !text.contains('─') && !text.contains("got:upper"));
        term.client.input(b"after\r".to_vec());
        term.wait_for("got:after");
    }

    #[test]
    fn leaving_an_empty_workspace_shows_the_first_shell_again() {
        let (_server, mut term) = answering();
        term.client.input(b"above\r".to_vec());
        term.wait_for("got:above");

        term.client.input(b"\x02J".to_vec());
        term.wait_until(|text| text.contains("Empty workspace") && !text.contains("got:above"));
        term.client.input(b"\x02c".to_vec());
        term.wait_for("ready");
        term.client.input(b"below\r".to_vec());
        term.wait_for("got:below");
        assert!(!term.text().contains("got:above"), "{}", term.text());

        term.client.input(b"\x02K".to_vec());
        term.wait_until(|text| text.contains("got:above") && !text.contains("got:below"));
    }

    #[test]
    fn scroll_mode_reads_the_history_and_returns_to_live_output() {
        let script = "i=1
            while [ $i -le 60 ]; do echo line$i.; i=$((i+1)); done
            while read line; do echo got:$line; done";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("line60.");
        assert!(!term.text().contains("line1."), "{}", term.text());

        term.client.input(b"\x02[g".to_vec());
        term.wait_until(|text| text.contains("line1.") && text.contains("[37/37]"));
        // Were it sent, the program would read it before the next line.
        term.client.input(b"x".to_vec());
        term.client.input(b"q".to_vec());
        term.wait_until(|text| text.contains("line60.") && !text.contains("[37/37]"));
        term.client.input(b"after\r".to_vec());
        term.wait_for("got:after");
        assert!(!term.text().contains("got:xafter"), "{}", term.text());
    }

    #[test]
    fn a_search_jumps_to_a_match_or_says_there_is_none() {
        let script = "i=1
            while [ $i -le 60 ]; do echo line$i.; i=$((i+1)); done
            sleep 60";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("line60.");

        // A row of its own, not the text at the prompt.
        let shows = |text: &str, line: &str| text.lines().any(|row| row.starts_with(line));
        term.client.input(b"\x02[/line7.\r".to_vec());
        term.wait_until(|text| shows(text, "line7."));

        term.client.input(b"/absent\r".to_vec());
        term.wait_for("no match [");
        term.client.input(b"q".to_vec());
        term.wait_until(|text| shows(text, "line60.") && !text.contains("no match"));
    }

    /// Shows frames until the bytes of one hold `wanted`: `Host` ignores OSC 52.
    fn wait_for_bytes(term: &mut Term, wanted: &[u8]) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match term.client.recv_timeout(left) {
                Ok(ToClient::Frame(bytes)) => {
                    term.host.feed(&bytes);
                    term.client.ack();
                    if bytes.windows(wanted.len()).any(|part| part == wanted) {
                        return;
                    }
                }
                other => panic!("{other:?} with the screen:\n{}", term.text()),
            }
        }
    }

    #[test]
    fn a_line_selected_in_the_history_is_copied() {
        let script = "i=1
            while [ $i -le 60 ]; do echo line$i.; i=$((i+1)); done
            sleep 60";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("line60.");

        term.client.input(b"\x02[gVy".to_vec());
        // `line1.` and its newline.
        wait_for_bytes(&mut term, b"\x1b]52;c;bGluZTEuCg==\x07");
    }

    #[test]
    fn a_copy_made_by_a_program_is_forwarded() {
        let script = "read line; printf '\\033]52;c;aGk=\\007'; sleep 60";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut term = Term::attach(&server);
        // Copied only once a client is there to take it.
        term.client.input(b"go\r".to_vec());
        wait_for_bytes(&mut term, b"\x1b]52;c;aGk=\x07");
    }

    #[test]
    fn typing_works_beside_a_flooding_pane() {
        let (_server, mut term) = answering();
        term.client.input(b"flood\r".to_vec());
        term.wait_for("flooding");
        term.client.input(b"\x02c".to_vec());
        term.client.input(b"hello\r".to_vec());
        term.wait_until(|text| text.contains("got:hello") && text.contains("flooding"));
    }

    #[test]
    fn closing_the_last_pane_ends_the_session() {
        let (server, term) = answering();
        term.client.input(b"\x02x".to_vec());
        assert_eq!(term.last_message(), ToClient::Exited);
        wait(server);
    }

    #[test]
    fn a_new_client_sees_the_earlier_output() {
        let server = start(
            options("/bin/sh", &["-c", "echo marker; sleep 60"]),
            settings(),
            VIEW,
        )
        .unwrap();
        let mut first = Term::attach(&server);
        first.wait_for("marker");
        first.client.input(b"\x02d".to_vec());
        assert_eq!(first.last_message(), ToClient::Detached);

        let mut second = Term::attach(&server);
        second.wait_for("marker");
        // Replaced without a detach of its own, then dropped.
        let mut third = Term::attach(&server);
        third.wait_for("marker");
        assert_eq!(second.last_message(), ToClient::Detached);
        drop(third);
        Term::attach(&server).wait_for("marker");

        drop(server);
    }

    #[test]
    fn a_split_client_detaches_when_its_input_is_dropped() {
        let (server, term) = answering();
        let (input, messages) = term.client.split();
        input.input(b"hello\r".to_vec());
        input.resize(VIEW);
        drop(input);
        loop {
            match messages.recv_timeout(TIMEOUT).expect("no message") {
                ToClient::Frame(_) => {}
                last => break assert_eq!(last, ToClient::Detached),
            }
        }
        drop(server);
    }

    #[test]
    fn dropping_the_server_ends_the_session() {
        let server = start(options("/bin/sh", &["-c", "sleep 60"]), settings(), VIEW).unwrap();
        let term = Term::attach(&server);
        drop(server);
        assert_eq!(term.last_message(), ToClient::Exited);
    }

    #[test]
    fn a_panic_in_the_core_ends_the_render_thread() {
        let (core, _messages) = channel();
        let (render, render_messages) = channel();
        let session = Core {
            options: options("/bin/sh", &[]),
            state: State::new(VIEW, settings()).0,
            panes: HashMap::new(),
            client: None,
            core,
            render,
        };
        let panicked = thread::spawn(move || {
            let _session = session;
            panic!("on purpose");
        });
        assert!(panicked.join().is_err());
        assert!(matches!(render_messages.try_recv(), Ok(RenderMsg::Exit)));
    }

    #[test]
    fn a_shell_that_exits_ends_the_session() {
        wait(start(options("/bin/sh", &["-c", "exit 0"]), settings(), VIEW).unwrap());
    }

    #[test]
    fn a_missing_program_ends_the_session() {
        wait(start(options("/nonexistent/program", &[]), settings(), VIEW).unwrap());
    }
}
