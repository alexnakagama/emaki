//! Runs the session on real threads. The core thread applies events to the
//! [`State`] and carries out its effects; it never locks a terminal, which is
//! left to the render thread.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::layout::PaneId;
use crate::protocol::Launch;
use crate::server::core::{Command, Effect, Event, Settings, State, update};
use crate::server::host::{GraphicsReplies, Replies, take_focus};
use crate::server::render::{self, ClientId, RenderMsg, ToClient};
use crate::term::{self, CellSize, Colours, MouseModes, PaneEvent, PaneInput, PaneOptions, Size};

/// What the core thread is told.
enum CoreMsg {
    /// A client joins. With `true`, the ones there are detached first.
    Attach(ClientId, Size, bool, Sender<ToClient>),
    Input(ClientId, Vec<u8>),
    Resize(ClientId, Size),
    /// The size of a cell of a client's terminal.
    Cell(ClientId, CellSize),
    Detach(ClientId),
    PaneExited(PaneId),
    /// A pane to be kept, whose program ended.
    PaneEnded(PaneId, Option<ExitStatus>),
    PaneMouse(PaneId, MouseModes),
    PaneTitle(PaneId, Option<String>),
    PaneBell(PaneId),
    PaneActivity(PaneId),
    /// What [`Load`] returned, when asked to reload.
    Reloaded(io::Result<Box<(PaneOptions, Settings)>>),
    /// Why a pane that no command from outside waits for could not be started.
    SpawnFailed(String),
    /// Why a finished pane's program could not be run again.
    RerunFailed(PaneId, String),
    /// A command from outside the session, and where to say what came of it.
    Run(String, Option<Launch>, Sender<Result<(), String>>),
    Shutdown,
}

/// Reads the settings anew: how to start a pane, and what the user chose.
pub type Load = fn() -> io::Result<(PaneOptions, Settings)>;

/// A running session. Dropping it ends the session.
pub struct Server {
    core: Sender<CoreMsg>,
    render: Sender<RenderMsg>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    /// The id of the next client to attach.
    next_client: AtomicU64,
}

impl Server {
    /// Attaches a client whose terminal has `size`, beside the ones there, or
    /// in their place with `takeover`. All are shown the same view. Once the
    /// session has ended, the client has nothing to receive.
    pub fn attach(&self, size: Size, takeover: bool) -> Client {
        let id = ClientId(self.next_client.fetch_add(1, Ordering::Relaxed));
        let (sender, messages) = channel();
        // Fails only if the session has ended, which drops the sender.
        let _ = self.core.send(CoreMsg::Attach(id, size, takeover, sender));
        Client {
            input: ClientInput {
                id,
                core: self.core.clone(),
                render: self.render.clone(),
            },
            messages,
        }
    }

    /// Runs the command named `command` on the focused pane, as its key would,
    /// starting `launch` in the pane it opens. Blocks until it is done, or
    /// returns why it was not.
    pub fn run(&self, command: String, launch: Option<Launch>) -> Result<(), String> {
        let (reply, result) = channel();
        // Fails only if the session has ended, which drops `reply`.
        let _ = self.core.send(CoreMsg::Run(command, launch, reply));
        result
            .recv()
            .unwrap_or_else(|_| Err("the session has ended".into()))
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

    /// Tells the session the size of a cell of the client's terminal.
    pub fn set_cell(&self, cell: CellSize) {
        let _ = self.core.send(CoreMsg::Cell(self.id, cell));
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
/// Every pane is started with `options`. A reload takes from `load` what can
/// change in a running session.
pub fn start(
    options: PaneOptions,
    settings: Settings,
    size: Size,
    load: Load,
) -> io::Result<Server> {
    let (core, messages) = channel();
    let (render, render_messages) = channel();
    let (mouse, theme, animation) = (settings.mouse, settings.theme, settings.animation);
    let render_thread = thread::Builder::new()
        .name("render".into())
        .spawn(move || render::run(render_messages, mouse, theme, animation))?;
    let (state, effects) = State::new(size, settings);
    let session = Core {
        options,
        load,
        state,
        panes: HashMap::new(),
        kept: HashMap::new(),
        clients: Vec::new(),
        view: size,
        waiting: Vec::new(),
        colours: Colours::default(),
        cell: CellSize::default(),
        graphics: false,
        hosts: HashMap::new(),
        focused: false,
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

/// What is known of one client's terminal.
struct Host {
    /// What it has yet to say of its colours.
    replies: Replies,
    /// What it has yet to say of showing images.
    graphics_replies: GraphicsReplies,
    /// Whether it has said that it can.
    graphics: bool,
    focused: bool,
    /// The size of one of its cells, unknown until it says.
    cell: CellSize,
}

/// The session has ended, or nothing can be drawn any more.
struct Stop;

/// How a kept pane was started.
struct Kept {
    /// The program and its arguments; `None` for the shell.
    command: Option<(String, Vec<String>)>,
    /// Where, if not in the session's own directory.
    cwd: Option<PathBuf>,
}

struct Core {
    options: PaneOptions,
    load: Load,
    state: State,
    panes: HashMap<PaneId, PaneInput>,
    /// How each kept pane was started. Once its program has ended, one opened
    /// from it takes its directory.
    kept: HashMap<PaneId, Kept>,
    /// The attached clients and their terminals' sizes, the least recently
    /// active first. The last one is the active one, whose size the view has.
    clients: Vec<(ClientId, Size)>,
    /// The size the session was last fitted to.
    view: Size,
    /// Input held back while another client's is incomplete, oldest first.
    waiting: Vec<(ClientId, Vec<u8>)>,
    /// The host terminals' colours, as last told by any client.
    colours: Colours,
    /// The active client's cell size, or the last one there was.
    cell: CellSize,
    /// Whether the active client's terminal shows images, or the last one did.
    graphics: bool,
    hosts: HashMap<ClientId, Host>,
    /// Whether any client's terminal has the focus, as last told the state.
    focused: bool,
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
            // Any message may have changed which client is the active one.
            self.fit_cell();
            self.fit_graphics();
        }
    }

    fn handle(&mut self, message: CoreMsg) -> Result<(), Stop> {
        match message {
            CoreMsg::Attach(id, size, takeover, sender) => {
                self.join(id, size, takeover, sender)?;
                self.fit_focus()
            }
            CoreMsg::Input(id, bytes) => {
                // A terminal's replies are not typing: taken out first, they
                // activate no client and reach no pane.
                let typed = self.hear(id, bytes)?;
                // Before the input, so a pane is told before what follows.
                self.fit_focus()?;
                if !typed.is_empty() {
                    self.input(id, typed)?;
                }
                self.release()?;
                // The input may have detached a client.
                self.fit_focus()
            }
            CoreMsg::Resize(id, size) => self.client_resized(id, size),
            CoreMsg::Cell(id, cell) => {
                if let Some(host) = self.hosts.get_mut(&id) {
                    host.cell = cell;
                }
                Ok(())
            }
            CoreMsg::Detach(id) => {
                self.leave(id)?;
                self.release()?;
                self.fit_focus()
            }
            CoreMsg::PaneExited(pane) => {
                self.apply(Event::PaneExited(pane))?;
                // No `Close` effect follows a pane that ended by itself.
                self.close(pane)
            }
            CoreMsg::PaneEnded(pane, status) => {
                self.apply(Event::PaneEnded(pane, status))?;
                // Its screen stays with the render thread; only the way to
                // the program goes.
                self.panes.remove(&pane);
                Ok(())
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
            CoreMsg::Reloaded(loaded) => self.reloaded(loaded),
            CoreMsg::SpawnFailed(error) => self.apply(Event::SpawnFailed(error)),
            CoreMsg::RerunFailed(pane, error) => self.apply(Event::RerunFailed(pane, error)),
            CoreMsg::Run(command, launch, reply) => {
                let (result, next) = match self.command(&command, launch) {
                    Ok(result) => (result, Ok(())),
                    // It was done, and ended the session.
                    Err(Stop) => (Ok(()), Err(Stop)),
                };
                // Fails only if who asked has gone.
                let _ = reply.send(result);
                next
            }
            CoreMsg::Shutdown => Err(Stop),
        }
    }

    fn join(
        &mut self,
        id: ClientId,
        size: Size,
        takeover: bool,
        sender: Sender<ToClient>,
    ) -> Result<(), Stop> {
        let attach = RenderMsg::Attach(id, size, sender);
        // Focused until its terminal says otherwise, which it may never do.
        let host = Host {
            replies: Replies::default(),
            graphics_replies: GraphicsReplies::default(),
            graphics: false,
            focused: true,
            cell: CellSize::default(),
        };
        self.hosts.insert(id, host);
        if !takeover
            && self.state.mid_input()
            && let Some(&(active, _)) = self.clients.last()
        {
            // `Event::Attach` would end what the active client is sending.
            self.clients.insert(self.clients.len() - 1, (id, size));
            self.render(attach)?;
            return self.render(RenderMsg::Active(active));
        }
        // Resized first, so the client's first frame has its size.
        self.view = size;
        self.apply(Event::Attach(size))?;
        if takeover {
            while self.drop_active()? {}
            self.waiting.clear();
        }
        self.clients.push((id, size));
        self.render(attach)
    }

    /// Takes what a client's terminal has said of its colours, images and focus
    /// out of its input, tells the panes any new colours and the render thread
    /// that the client shows images, and returns the rest.
    fn hear(&mut self, id: ClientId, bytes: Vec<u8>) -> Result<Vec<u8>, Stop> {
        let Some(host) = self.hosts.get_mut(&id) else {
            return Ok(bytes);
        };
        let before = self.colours.clone();
        let rest = host.replies.take(bytes, &mut self.colours);
        let (rest, graphics) = host.graphics_replies.take(rest);
        let (typed, focused) = take_focus(rest);
        let shows = graphics == Some(true) && !host.graphics;
        host.graphics |= shows;
        host.focused = focused.unwrap_or(host.focused);
        if self.colours != before {
            for input in self.panes.values() {
                input.set_colours(&self.colours);
            }
        }
        if shows {
            self.render(RenderMsg::Graphics(id, true))?;
        }
        Ok(typed)
    }

    /// Applies what a client typed, or holds it back while another client's
    /// input is incomplete.
    fn input(&mut self, id: ClientId, bytes: Vec<u8>) -> Result<(), Stop> {
        // It may have been let go while this was on its way.
        let Some(at) = self.position(id) else {
            return Ok(());
        };
        if at + 1 < self.clients.len() {
            if self.state.mid_input() {
                self.waiting.push((id, bytes));
                return Ok(());
            }
            let client = self.clients.remove(at);
            self.clients.push(client);
            self.render(RenderMsg::Active(id))?;
        }
        // Applied before the view is fitted, so that a click lands on what the
        // client was shown.
        self.apply(Event::Input(bytes))?;
        if self.position(id).is_some() {
            self.fit()
        } else {
            self.take_over()
        }
    }

    /// Applies the input held back that no longer has to wait. What a client
    /// sent stays in order, as the active one's goes first.
    fn release(&mut self) -> Result<(), Stop> {
        loop {
            let at = if self.state.mid_input() {
                let active = self.clients.last().map(|&(id, _)| id);
                let mut waiting = self.waiting.iter();
                waiting.position(|&(id, _)| Some(id) == active)
            } else {
                (!self.waiting.is_empty()).then_some(0)
            };
            let Some(at) = at else {
                return Ok(());
            };
            let (id, bytes) = self.waiting.remove(at);
            self.input(id, bytes)?;
        }
    }

    fn client_resized(&mut self, id: ClientId, size: Size) -> Result<(), Stop> {
        let Some(at) = self.position(id) else {
            return Ok(());
        };
        self.clients[at].1 = size;
        self.render(RenderMsg::ClientSize(id, size))?;
        self.fit()
    }

    /// Lets go of a client that has left.
    fn leave(&mut self, id: ClientId) -> Result<(), Stop> {
        let Some(at) = self.position(id) else {
            return Ok(());
        };
        let active = at + 1 == self.clients.len();
        self.clients.remove(at);
        self.hosts.remove(&id);
        self.waiting.retain(|&(from, _)| from != id);
        self.render(RenderMsg::Detach(id))?;
        if active { self.take_over() } else { Ok(()) }
    }

    /// Detaches the active client, if there is one. True if there was.
    fn drop_active(&mut self) -> Result<bool, Stop> {
        let Some((id, _)) = self.clients.pop() else {
            return Ok(false);
        };
        self.hosts.remove(&id);
        self.waiting.retain(|&(from, _)| from != id);
        self.render(RenderMsg::Detach(id))?;
        Ok(true)
    }

    /// Makes the most recently active client left the active one.
    fn take_over(&mut self) -> Result<(), Stop> {
        let Some(&(id, size)) = self.clients.last() else {
            return Ok(());
        };
        self.render(RenderMsg::Active(id))?;
        self.view = size;
        self.apply(Event::Attach(size))
    }

    /// Fits the session to the active client's terminal. Not for use while
    /// effects are carried out, as a later `Draw` would restore the old scene.
    fn fit(&mut self) -> Result<(), Stop> {
        match self.clients.last() {
            Some(&(_, size)) if size != self.view => {
                self.view = size;
                self.apply(Event::Resize(size))
            }
            _ => Ok(()),
        }
    }

    /// Tells the panes if the active client's cell size changed. With no
    /// client they keep the last one.
    fn fit_cell(&mut self) {
        let active = self.clients.last();
        let Some(host) = active.and_then(|(id, _)| self.hosts.get(id)) else {
            return;
        };
        if host.cell != self.cell {
            self.cell = host.cell;
            for input in self.panes.values() {
                input.set_cell(self.cell);
            }
        }
    }

    /// Tells the panes if whether the active client's terminal shows images
    /// changed. With no client they keep the last answer.
    fn fit_graphics(&mut self) {
        let active = self.clients.last();
        let Some(host) = active.and_then(|(id, _)| self.hosts.get(id)) else {
            return;
        };
        if host.graphics != self.graphics {
            self.graphics = host.graphics;
            for input in self.panes.values() {
                input.set_graphics(self.graphics);
            }
        }
    }

    /// Tells the state if whether any client's terminal has the focus changed.
    fn fit_focus(&mut self) -> Result<(), Stop> {
        let focused = self.hosts.values().any(|host| host.focused);
        if focused == self.focused {
            return Ok(());
        }
        self.focused = focused;
        self.apply(Event::HostFocus(focused))
    }

    fn position(&self, id: ClientId) -> Option<usize> {
        self.clients.iter().position(|&(client, _)| client == id)
    }

    /// Runs a command asked for from outside. The inner error says why it was
    /// refused or did not work.
    fn command(&mut self, name: &str, launch: Option<Launch>) -> Result<Result<(), String>, Stop> {
        let command: Command = match name.parse() {
            Ok(command) => command,
            Err(error) => return Ok(Err(error)),
        };
        if !command.scriptable() {
            return Ok(Err(format!("`{name}` can't be run from outside")));
        }
        if launch.is_some() && !command.opens() {
            return Ok(Err(format!("`{name}` takes no program")));
        }
        // Moving the focus would split the paste between two panes.
        if self.state.mid_input() {
            return Ok(Err("a paste is under way; try again".into()));
        }
        let launch = launch.filter(|launch| !launch.argv.is_empty());
        let keep = launch.as_ref().is_some_and(|launch| launch.keep);
        let (mut argv, mut cwd) = launch.map(|launch| (launch.argv, launch.cwd)).unzip();
        let program = argv.as_ref().and_then(|argv| argv.first().cloned());
        let mut opened = None;
        let mut rerun = None;
        for effect in update(&mut self.state, Event::Run(command)) {
            match effect {
                Effect::Spawn {
                    pane, size, from, ..
                } => {
                    opened = Some(self.spawn(pane, size, from, argv.take(), cwd.take(), keep)?);
                }
                Effect::Rerun { pane, size } => rerun = Some(self.rerun(pane, size)?),
                effect => self.carry_out(vec![effect])?,
            }
        }
        if command == Command::Rerun {
            let none = || Err("the focused pane has no finished program to run again".into());
            return Ok(rerun.unwrap_or_else(none));
        }
        Ok(match opened {
            Some(Ok(())) => Ok(()),
            Some(Err(error)) => Err(could_not_start(program.as_deref(), &error)),
            None if command.opens() => Err("no room for another pane".into()),
            None => Ok(()),
        })
    }

    fn apply(&mut self, event: Event) -> Result<(), Stop> {
        let effects = update(&mut self.state, event);
        self.carry_out(effects)
    }

    fn carry_out(&mut self, effects: Vec<Effect>) -> Result<(), Stop> {
        for effect in effects {
            match effect {
                // A pane that could not be started is closed like any other.
                Effect::Spawn {
                    pane,
                    size,
                    from,
                    program,
                    keep,
                } => {
                    let name = program.as_ref().and_then(|argv| argv.first().cloned());
                    if let Err(error) = self.spawn(pane, size, from, program, None, keep)? {
                        let error = could_not_start(name.as_deref(), &error);
                        // After the pane's exit, which `spawn` queued.
                        let _ = self.core.send(CoreMsg::SpawnFailed(error));
                    }
                }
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
                // Why it failed is said by `RerunFailed`.
                Effect::Rerun { pane, size } => _ = self.rerun(pane, size)?,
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
                Effect::Focus { pane, focused } => {
                    if let Some(input) = self.panes.get_mut(&pane) {
                        input.focus(focused);
                    }
                }
                Effect::Draw(scene) => self.render(RenderMsg::Scene(Box::new(scene)))?,
                // Who takes over is seen to once all effects are carried out.
                Effect::Detach => _ = self.drop_active()?,
                Effect::Reload => self.reload(),
                Effect::Exit => return Err(Stop),
            }
        }
        Ok(())
    }

    /// Starts the shell in `pane`, or `program` in its place, in `cwd` or
    /// else the directory of `from`. With `keep`, the pane stays after the
    /// program ends. The inner error is why it could not be started.
    fn spawn(
        &mut self,
        pane: PaneId,
        size: Size,
        from: Option<PaneId>,
        program: Option<Vec<String>>,
        cwd: Option<PathBuf>,
        keep: bool,
    ) -> Result<io::Result<()>, Stop> {
        let mut options = self.options.clone();
        let from_cwd = || {
            let from = from?;
            let live = self.panes.get(&from).and_then(|input| input.cwd());
            // A finished program has no directory left to ask for.
            live.or_else(|| self.kept.get(&from)?.cwd.clone())
        };
        if let Some(cwd) = cwd.or_else(from_cwd) {
            options.cwd = Some(cwd);
        }
        if let Some(mut argv) = program
            && !argv.is_empty()
        {
            let program = argv.remove(0);
            options.command = Some((program, argv));
        }
        let started = self.start(pane, size, options, keep)?;
        if started.is_err() {
            // Queued, so the other effects are carried out first. It cannot
            // fail: this thread holds the receiver.
            let _ = self.core.send(CoreMsg::PaneExited(pane));
        }
        Ok(started)
    }

    /// Starts `pane` with `options`, giving it a new screen. With `keep`, the
    /// pane stays after the program ends. The inner error is why it could not
    /// be started.
    fn start(
        &mut self,
        pane: PaneId,
        size: Size,
        options: PaneOptions,
        keep: bool,
    ) -> Result<io::Result<()>, Stop> {
        let core = self.core.clone();
        let render = self.render.clone();
        let on_event = move |event| match event {
            // Sends fail only once the session is ending.
            PaneEvent::Dirty => _ = render.send(RenderMsg::Dirty(pane)),
            PaneEvent::Exited(status) if keep => {
                _ = core.send(CoreMsg::PaneEnded(pane, status));
            }
            PaneEvent::Exited(_) => _ = core.send(CoreMsg::PaneExited(pane)),
            PaneEvent::Copy(text) => _ = render.send(RenderMsg::Copy(text)),
            PaneEvent::Mouse(modes) => _ = core.send(CoreMsg::PaneMouse(pane, modes)),
            PaneEvent::Title(title) => _ = core.send(CoreMsg::PaneTitle(pane, title)),
            PaneEvent::Bell => _ = core.send(CoreMsg::PaneBell(pane)),
            PaneEvent::Activity => _ = core.send(CoreMsg::PaneActivity(pane)),
        };
        let kept = keep.then(|| Kept {
            command: options.command.clone(),
            cwd: options.cwd.clone(),
        });
        match term::spawn(options, size, on_event) {
            Ok((input, screen)) => {
                input.set_colours(&self.colours);
                input.set_cell(self.cell);
                input.set_graphics(self.graphics);
                self.panes.insert(pane, input);
                if let Some(kept) = kept {
                    self.kept.insert(pane, kept);
                }
                self.render(RenderMsg::Open(pane, Box::new(screen)))?;
                Ok(Ok(()))
            }
            Err(error) => Ok(Err(error)),
        }
    }

    /// Runs the program of the kept pane `pane` again, as it was first
    /// started. The inner error says why it could not be.
    fn rerun(&mut self, pane: PaneId, size: Size) -> Result<Result<(), String>, Stop> {
        let mut options = self.options.clone();
        if let Some(kept) = self.kept.get(&pane) {
            options.command = kept.command.clone();
            options.cwd = kept.cwd.clone();
        }
        let program = options.command.as_ref().map(|(program, _)| program.clone());
        Ok(self.start(pane, size, options, true)?.map_err(|error| {
            let error = could_not_start(program.as_deref(), &error);
            // Queued, so the other effects are carried out first. It cannot
            // fail: this thread holds the receiver.
            let _ = self.core.send(CoreMsg::RerunFailed(pane, error.clone()));
            error
        }))
    }

    /// Loads the settings on a thread of their own, as a disk may be slow.
    fn reload(&self) {
        let load = self.load;
        let core = self.core.clone();
        let started = thread::Builder::new()
            .name("reload".into())
            // Fails only once the session is ending.
            .spawn(move || _ = core.send(CoreMsg::Reloaded(load().map(Box::new))));
        if let Err(error) = started {
            // It cannot fail: this thread holds the receiver.
            let _ = self.core.send(CoreMsg::Reloaded(Err(error)));
        }
    }

    /// Applies what was loaded. Of the pane options, the environment and the
    /// directory stay as the session started with them.
    fn reloaded(&mut self, loaded: io::Result<Box<(PaneOptions, Settings)>>) -> Result<(), Stop> {
        let (options, settings) = match loaded {
            Ok(loaded) => *loaded,
            Err(error) => return self.apply(Event::Reloaded(Err(error.to_string()))),
        };
        self.options.command = options.command;
        self.options.scrollback = options.scrollback;
        self.options.highlight = options.highlight;
        // Before the event, so that its scene is drawn with these.
        self.render(RenderMsg::Configure {
            mouse: settings.mouse,
            theme: settings.theme,
            animation: settings.animation,
            highlight: options.highlight,
        })?;
        self.apply(Event::Reloaded(Ok(Box::new(settings))))
    }

    /// Drops both handles of a pane.
    fn close(&mut self, pane: PaneId) -> Result<(), Stop> {
        self.panes.remove(&pane);
        self.kept.remove(&pane);
        self.render(RenderMsg::Close(pane))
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

/// Says that `program`, or else the shell, could not be started.
fn could_not_start(program: Option<&str>, error: &io::Error) -> String {
    let program = program.map_or("the shell".into(), |name| format!("`{name}`"));
    format!("could not start {program}: {error}")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Instant;

    use super::*;
    use crate::server::core::{Bindings, Key, Program};
    use crate::term::testing::Host;

    /// The defaults without the status bar, so panes are as tall as the view.
    fn settings() -> Settings {
        Settings {
            status_bar: false,
            ..Settings::default()
        }
    }

    /// As [`super::start`], for a session that is not reloaded.
    fn start(options: PaneOptions, settings: Settings, size: Size) -> io::Result<Server> {
        super::start(options, settings, size, || {
            Err(io::Error::other("no reload"))
        })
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
            Self::attach_sized(server, VIEW)
        }

        /// Joins the clients there with a terminal of `size`.
        fn attach_sized(server: &Server, size: Size) -> Self {
            Self {
                client: server.attach(size, false),
                host: Host::new(size),
            }
        }

        /// Detaches the clients there.
        fn take_over(server: &Server) -> Self {
            Self {
                client: server.attach(VIEW, true),
                host: Host::new(VIEW),
            }
        }

        fn send(&self, bytes: &[u8]) {
            self.client.input(bytes.to_vec());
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

    fn launch(argv: &[&str], cwd: &str) -> Option<Launch> {
        Some(Launch {
            argv: argv.iter().map(|&arg| arg.into()).collect(),
            cwd: cwd.into(),
            keep: false,
        })
    }

    #[test]
    fn a_launched_program_shows_its_output_from_its_directory() {
        let (server, mut term) = answering();
        let script = "echo in:$(pwd):$0; read line";
        let launched = launch(&["/bin/sh", "-c", script, "arg"], "/");
        server.run("open-below".into(), launched).unwrap();
        term.wait_for("in:/:arg");
    }

    #[test]
    fn a_command_that_cannot_be_run_says_why() {
        let (server, mut term) = answering();
        let run = |command: &str, launched| server.run(command.into(), launched).unwrap_err();
        assert_eq!(run("nothing", None), "unknown command `nothing`");
        assert_eq!(run("detach", None), "`detach` can't be run from outside");
        let launched = launch(&["true"], "/");
        assert_eq!(run("zoom", launched), "`zoom` takes no program");
        let launched = launch(&["/nonexistent"], "/");
        let error = run("open", launched);
        assert!(
            error.starts_with("could not start `/nonexistent`: "),
            "{error}"
        );
        // The pane it was to run in is closed, and the session goes on.
        term.send(b"still\r");
        term.wait_for("got:still");

        // Half a paste.
        term.send(b"\x1b[200~half");
        assert_eq!(run("open", None), "a paste is under way; try again");
    }

    #[test]
    fn opening_without_room_says_so() {
        let size = Size { cols: 80, rows: 2 };
        let server = start(options("/bin/sh", &["-c", "read line"]), settings(), size).unwrap();
        let error = server.run("open-below".into(), None).unwrap_err();
        assert_eq!(error, "no room for another pane");
    }

    #[test]
    fn closing_the_last_pane_from_outside_succeeds() {
        let (server, term) = answering();
        assert_eq!(server.run("close".into(), None), Ok(()));
        assert_eq!(term.last_message(), ToClient::Exited);
        let error = server.run("close".into(), None).unwrap_err();
        assert_eq!(error, "the session has ended");
        wait(server);
    }

    #[test]
    fn a_key_whose_program_cannot_be_started_says_why() {
        let program = Program {
            open: Command::Open,
            argv: vec!["/nonexistent".into()],
            keep: false,
        };
        let bindings = Bindings::default().with_programs([(Key::Char('g'), program)]);
        let settings = Settings {
            bindings: bindings.unwrap(),
            ..settings()
        };
        let size = Size { cols: 80, rows: 24 };
        let server = start(options("/bin/sh", &["-c", "read line"]), settings, size).unwrap();
        let mut term = Term::attach_sized(&server, size);
        term.client.input(b"\x02g".to_vec());
        term.wait_for("could not start `/nonexistent`: ");
    }

    /// A session of `shell` whose `ctrl-b g` runs `argv` in a kept pane.
    fn keeping(shell: &str, argv: &[&str]) -> (Server, Term) {
        let program = Program {
            open: Command::Open,
            argv: argv.iter().map(|&arg| arg.into()).collect(),
            keep: true,
        };
        let bindings = Bindings::default().with_programs([(Key::Char('g'), program)]);
        let settings = Settings {
            bindings: bindings.unwrap(),
            ..settings()
        };
        let server = start(options("/bin/sh", &["-c", shell]), settings, VIEW).unwrap();
        let term = Term::attach(&server);
        (server, term)
    }

    #[test]
    fn a_kept_pane_stays_after_its_program_until_enter() {
        let shell = "echo ready; while read line; do echo got:$line; done";
        let (_server, mut term) = keeping(shell, &["/bin/sh", "-c", "echo bye; exit 3"]);
        term.wait_for("ready");
        term.client.input(b"\x02g".to_vec());
        term.wait_until(|text| text.contains("bye") && text.contains("exited 3"));

        term.client.input(b"dropped".to_vec());
        term.client.input(b"\r".to_vec());
        term.wait_until(|text| !text.contains("bye"));
        term.client.input(b"after\r".to_vec());
        term.wait_for("got:after");
    }

    #[test]
    fn a_pane_opened_from_a_finished_one_starts_in_its_directory() {
        // The kept program starts where the first shell has gone to.
        let shell = "echo at:$(pwd); cd /usr; echo ready; read line";
        let (_server, mut term) = keeping(shell, &["true"]);
        term.wait_for("ready");
        term.client.input(b"\x02g".to_vec());
        term.wait_for("exited 0");
        term.client.input(b"\x02c".to_vec());
        term.wait_for("at:/usr");
    }

    #[test]
    fn a_kept_program_that_cannot_be_started_leaves_no_pane() {
        let (_server, mut term) = keeping("echo ready; read line", &["/nonexistent"]);
        term.wait_for("ready");
        term.client.input(b"\x02g".to_vec());
        term.wait_until(|text| {
            text.contains("could not start `/nonexistent`: ") && !text.contains('│')
        });
    }

    /// A new directory, removed with all in it when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("emaki-{name}-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Says on its screen where it runs and how often `ran` has been
    /// appended to, so each run shows something new. Only the directory's name
    /// is shown, as a whole path may not fit on one line.
    const COUNTING: &str =
        r#"echo x >>ran; echo "run $(($(wc -l <ran))) in $(basename "$(pwd)")"; exit 3"#;

    /// A session with `argv` finished in a focused, kept pane started in `dir`.
    fn finished(argv: &[&str], dir: &Path) -> (Server, Term) {
        let (server, mut term) = answering();
        let launched = Launch {
            argv: argv.iter().map(|&arg| arg.into()).collect(),
            cwd: dir.into(),
            keep: true,
        };
        server.run("open-below".into(), Some(launched)).unwrap();
        term.wait_for("exited 3");
        (server, term)
    }

    #[test]
    fn a_finished_program_runs_again_where_it_first_started() {
        let dir = TempDir::new("rerun");
        let (server, mut term) = finished(&["/bin/sh", "-c", COUNTING], dir.path());
        let name = dir.path().file_name().unwrap();
        let at = format!("in {}", name.display());
        term.wait_for(&format!("run 1 {at}"));
        for run in 2..=3 {
            assert_eq!(server.run("rerun".into(), None), Ok(()));
            term.wait_until(|text| {
                text.contains(&format!("run {run} {at}")) && text.contains("exited 3")
            });
            let old = format!("run {} ", run - 1);
            assert!(!term.text().contains(&old), "{}", term.text());
        }
    }

    #[test]
    fn a_program_that_is_gone_leaves_its_pane_and_old_output() {
        let dir = TempDir::new("rerun-gone");
        let script = dir.path().join("once");
        fs::write(&script, "#!/bin/sh\necho output; exit 3\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let program = script.to_str().unwrap();
        let (server, mut term) = finished(&[program], dir.path());
        term.wait_for("output");
        fs::remove_file(&script).unwrap();

        let error = server.run("rerun".into(), None).unwrap_err();
        let wanted = format!("could not start `{program}`: ");
        assert!(error.starts_with(&wanted), "{error}");
        term.wait_until(|text| text.contains("could not start `") && text.contains("output"));
    }

    #[test]
    fn a_rerun_is_refused_for_a_running_pane_or_with_a_program() {
        let (server, _term) = answering();
        let error = server.run("rerun".into(), None).unwrap_err();
        assert_eq!(
            error,
            "the focused pane has no finished program to run again"
        );
        let error = server.run("rerun".into(), launch(&["true"], "/"));
        assert_eq!(error.unwrap_err(), "`rerun` takes no program");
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
        let mut third = Term::take_over(&server);
        third.wait_for("marker");
        assert_eq!(second.last_message(), ToClient::Detached);
        drop(third);
        Term::attach(&server).wait_for("marker");

        drop(server);
    }

    const SMALL: Size = Size { cols: 60, rows: 20 };

    /// A session whose pane keeps printing its size.
    fn sizing() -> Server {
        let script = "stty -echo; while sleep 0.05; do stty size; done";
        start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap()
    }

    /// Whether the size printed last is `wanted`.
    fn last(wanted: &'static str) -> impl Fn(&str) -> bool {
        move |text| {
            let mut lines = text.lines().map(str::trim_end);
            lines.rfind(|line| !line.is_empty()) == Some(wanted)
        }
    }

    #[test]
    fn typing_in_a_client_fits_the_view_to_it() {
        let server = sizing();
        let mut large = Term::attach(&server);
        large.wait_until(last("24 80"));
        let mut small = Term::attach_sized(&server, SMALL);
        small.wait_until(last("20 60"));

        large.send(b"x");
        large.wait_until(last("24 80"));
        small.send(b"x");
        small.wait_until(last("20 60"));
    }

    #[test]
    fn a_resize_or_a_departure_fits_the_view_to_the_active_client() {
        let server = sizing();
        let mut first = Term::attach(&server);
        first.wait_until(last("24 80"));
        let second = Term::attach_sized(&server, SMALL);
        first.wait_until(last("20 60"));

        // Kept for when it is the active one.
        first.client.resize(Size { cols: 70, rows: 22 });
        second.client.resize(Size { cols: 50, rows: 18 });
        first.wait_until(last("18 50"));
        drop(second);
        first.wait_until(last("22 70"));
    }

    #[test]
    fn the_detach_key_detaches_only_who_typed_it() {
        let (server, first) = answering();
        let mut second = Term::attach(&server);
        second.wait_for("ready");

        first.send(b"\x02d");
        assert_eq!(first.last_message(), ToClient::Detached);
        second.send(b"hello\r");
        second.wait_for("got:hello");
    }

    #[test]
    fn a_split_paste_is_not_mixed_with_what_others_type() {
        let (server, mut first) = answering();
        first.send(b"\x1b[200~pas");
        // Joining must not end the paste either.
        let second = Term::attach(&server);
        second.send(b"typed\r");
        first.send(b"ted\x1b[201~\r");
        first.wait_until(|text| text.contains("got:pasted") && text.contains("got:typed"));
    }

    #[test]
    fn leaving_in_the_middle_of_a_paste_frees_the_input_held_back() {
        let (server, first) = answering();
        let mut second = Term::attach(&server);
        first.send(b"\x1b[200~lost ");
        second.send(b"typed\r");
        drop(first);
        second.wait_for("got:lost typed");
    }

    #[test]
    fn a_colour_reply_answers_the_pane_and_is_not_typed() {
        // Shows the 24 bytes of the answer without its escape and BEL, then the
        // size, then the next line it reads.
        let script = "stty raw -echo; printf '\\033]11;?\\007asked '
            head -c 24 | tr -d '\\033\\007'; stty sane -echo
            sleep 0.2; echo; stty size; read line; echo then:$line.; sleep 60";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut large = Term::attach(&server);
        large.wait_for("asked");
        let mut small = Term::attach_sized(&server, SMALL);
        small.wait_for("asked");

        large.send(b"\x1b]11;rgb:1212/3434/5656\x07");
        small.wait_for("]11;rgb:1212/3434/5656");
        // The view still has the size of the client that did not reply.
        small.wait_for("20 60");
        small.send(b"x\r");
        small.wait_for("then:x.");
    }

    #[test]
    fn a_pane_has_the_cell_size_of_the_active_client() {
        // Asks for its size in pixels after two bytes, which are sent apart:
        // the first makes its client active, whose cell the pane is then told.
        let script = "stty raw -echo; printf 'ready '
            while head -c 2 >/dev/null; do printf '\\033[14t'; head -c 12 | tr -d '\\033'; done";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let cell = |width, height| CellSize { width, height };
        let mut first = Term::attach(&server);
        first.client.input.set_cell(cell(10, 20));
        first.wait_for("ready");
        let mut second = Term::attach(&server);
        second.client.input.set_cell(cell(9, 18));
        second.wait_for("ready");

        first.send(b"a");
        first.send(b"b");
        first.wait_for("[4;480;800t");
        second.send(b"c");
        second.send(b"d");
        second.wait_for("[4;432;720t");
    }

    #[test]
    fn a_pane_learns_that_images_work_and_the_reply_is_not_typed() {
        // After a byte, asks whether an image can be sent and shows the answer
        // without its escapes, then the next byte it reads.
        let script = "stty raw -echo; printf 'ready '; head -c 1 >/dev/null
            printf '\\033_Gi=1,a=q,s=1,v=1,f=24;AAAA\\033\\\\'
            head -c 11 | tr -d '\\033\\\\'; printf ' then:'; head -c 1; sleep 60";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("ready");
        term.send(b"\x1b_Gi=31,e=T,U=1;OK\x1b\\");
        term.send(b"a");
        term.wait_for("_Gi=1;OK");
        term.send(b"b");
        term.wait_for("then:b");
    }

    /// A session whose pane asks to be told of its focus, and shows what it
    /// reads.
    fn told_of_focus() -> (Server, Term) {
        let script = "stty raw -echo; printf '\\033[?1004hready\\r\\n'; exec cat -v";
        let server = start(options("/bin/sh", &["-c", script]), settings(), VIEW).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("ready");
        (server, term)
    }

    #[test]
    fn the_focus_is_lost_when_no_client_has_it() {
        let (server, first) = told_of_focus();
        let mut second = Term::attach(&server);
        second.wait_for("ready");

        // The other client still has the focus.
        first.send(b"\x1b[O");
        second.send(b"x");
        second.send(b"\x1b[O");
        second.wait_for("x^[[O");
        assert!(!second.text().contains("^[[Ox"), "{}", second.text());

        first.send(b"\x1b[Iy");
        second.wait_for("x^[[O^[[Iy");
    }

    #[test]
    fn a_pane_is_told_of_detaching_and_attaching() {
        let (server, first) = told_of_focus();
        drop(first);
        Term::attach(&server).wait_for("^[[O^[[I");
    }

    #[test]
    fn a_focus_report_does_not_activate_its_client() {
        let server = sizing();
        let mut large = Term::attach(&server);
        large.wait_until(last("24 80"));
        let small = Term::attach_sized(&server, SMALL);
        large.wait_until(last("20 60"));

        large.send(b"\x1b[O\x1b[I");
        // Followed only if its client is still the active one.
        small.client.resize(Size { cols: 50, rows: 18 });
        large.wait_until(last("18 50"));
    }

    #[test]
    fn taking_over_detaches_every_client() {
        let (server, first) = answering();
        let second = Term::attach(&server);
        let mut third = Term::take_over(&server);
        assert_eq!(first.last_message(), ToClient::Detached);
        assert_eq!(second.last_message(), ToClient::Detached);
        third.send(b"hello\r");
        third.wait_for("got:hello");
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
            load: || Err(io::Error::other("no reload")),
            state: State::new(VIEW, settings()).0,
            panes: HashMap::new(),
            kept: HashMap::new(),
            clients: Vec::new(),
            view: VIEW,
            waiting: Vec::new(),
            colours: Colours::default(),
            cell: CellSize::default(),
            graphics: false,
            hosts: HashMap::new(),
            focused: false,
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
    fn a_reload_starts_new_panes_with_what_was_loaded() {
        fn load() -> io::Result<(PaneOptions, Settings)> {
            let script = "echo loaded; sleep 60";
            Ok((options("/bin/sh", &["-c", script]), settings()))
        }
        let first = options("/bin/sh", &["-c", "echo first; sleep 60"]);
        let server = super::start(first, settings(), VIEW, load).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("first");

        term.send(b"\x02r");
        term.wait_for("Settings reloaded");
        term.send(b"\x02c");
        term.wait_for("loaded");
        assert!(term.text().contains("first"), "{}", term.text());
    }

    #[test]
    fn a_reload_that_fails_says_why() {
        let script = "echo ready; sleep 60";
        let load: Load = || Err(io::Error::other("broken file"));
        let options = options("/bin/sh", &["-c", script]);
        let server = super::start(options, settings(), VIEW, load).unwrap();
        let mut term = Term::attach(&server);
        term.wait_for("ready");

        term.send(b"\x02r");
        term.wait_for("broken file");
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
