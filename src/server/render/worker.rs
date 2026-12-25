//! The render thread: the only one that locks terminals, and the one that sends
//! the client everything it gets.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::Scene;
use super::pacer::Pacer;
use super::painter::Painter;
use crate::layout::PaneId;
use crate::term::{Color, Screen, Scroll, Size};

/// The longest text forwarded to a clipboard. One much longer would not fit in
/// a frame the client accepts.
const MAX_COPY: usize = 4 << 20;

/// Tells one client from the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientId(pub(in crate::server) u64);

/// What a client is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToClient {
    /// Bytes for the client's terminal. Ack them to get the next frame.
    Frame(Vec<u8>),
    /// The client was let go, or replaced by another.
    Detached,
    /// The session ended.
    Exited,
}

pub(in crate::server) enum RenderMsg {
    Open(PaneId, Box<dyn Screen>),
    Close(PaneId),
    Resize(PaneId, Size),
    Scroll(PaneId, Scroll),
    /// Text to look for in the pane's history.
    Search(PaneId, String),
    Dirty(PaneId),
    /// Text for the client's clipboard.
    Copy(String),
    Scene(Box<Scene>),
    Attach(ClientId, Sender<ToClient>),
    Detach(ClientId),
    Ack(ClientId),
    Exit,
}

#[derive(Default)]
struct Worker {
    painter: Painter,
    pacer: Pacer,
    client: Option<(ClientId, Sender<ToClient>)>,
    /// Goes out with the next frame.
    copied: Option<String>,
}

impl Worker {
    /// Returns `false` once the thread should end.
    fn handle(&mut self, message: RenderMsg) -> bool {
        match message {
            RenderMsg::Open(pane, screen) => {
                self.painter.open(pane, screen);
                self.pacer.request();
            }
            RenderMsg::Close(pane) => {
                self.painter.close(pane);
                self.pacer.request();
            }
            RenderMsg::Resize(pane, size) => {
                self.painter.resize(pane, size);
                self.pacer.request();
            }
            RenderMsg::Scroll(pane, scroll) => {
                self.painter.scroll(pane, scroll);
                self.pacer.request();
            }
            RenderMsg::Search(pane, text) => {
                self.painter.search(pane, &text);
                self.pacer.request();
            }
            RenderMsg::Dirty(pane) => {
                if self.painter.dirty(pane) {
                    self.pacer.request();
                }
            }
            RenderMsg::Copy(text) => {
                if self.client.is_some() && text.len() <= MAX_COPY {
                    self.copied = Some(text);
                    self.pacer.request();
                }
            }
            RenderMsg::Scene(scene) => {
                self.painter.set_scene(*scene, Instant::now());
                self.pacer.request();
            }
            RenderMsg::Attach(id, sender) => {
                self.let_go(ToClient::Detached);
                self.client = Some((id, sender));
                self.copied = None;
                self.painter.forget_frame();
                self.pacer.reset();
                self.pacer.request();
            }
            RenderMsg::Detach(id) => {
                if self.is_client(id) {
                    self.let_go(ToClient::Detached);
                }
            }
            RenderMsg::Ack(id) => {
                if self.is_client(id) {
                    self.pacer.acked();
                }
            }
            RenderMsg::Exit => {
                self.let_go(ToClient::Exited);
                return false;
            }
        }
        true
    }

    fn is_client(&self, id: ClientId) -> bool {
        self.client
            .as_ref()
            .is_some_and(|&(client, _)| client == id)
    }

    /// Drops the client, telling it why.
    fn let_go(&mut self, last: ToClient) {
        if let Some((_, sender)) = self.client.take() {
            // It may be gone already.
            let _ = sender.send(last);
        }
    }

    fn draw(&mut self, now: Instant) {
        let Some((_, sender)) = &self.client else {
            return;
        };
        let mut bytes = Vec::new();
        self.painter.paint(now, &mut bytes);
        if let Some(text) = self.copied.take() {
            // OSC 52: set the clipboard of the client's terminal.
            bytes.extend_from_slice(b"\x1b]52;c;");
            bytes.extend_from_slice(STANDARD.encode(text).as_bytes());
            bytes.push(b'\x07');
        }
        let sent = !bytes.is_empty();
        if sent && sender.send(ToClient::Frame(bytes)).is_err() {
            self.client = None;
        }
        self.pacer.drawn(now, sent);
        if self.painter.sliding() {
            self.pacer.request();
        }
    }
}

/// Handles messages and draws until told to exit, or until no one can send.
/// `animation` is how long the strip takes to slide; zero means it jumps.
/// `mouse` is whether the client's terminal is asked to report the mouse, and
/// `accent` marks what has the focus.
pub(in crate::server) fn run(
    messages: Receiver<RenderMsg>,
    animation: Duration,
    mouse: bool,
    accent: Color,
) {
    let mut worker = Worker {
        painter: Painter::new(animation, mouse, accent),
        ..Worker::default()
    };
    loop {
        // Without a client nothing is copied or drawn.
        let wait = match worker.client {
            Some(_) => worker.pacer.wait(Instant::now()),
            None => None,
        };
        let message = match wait {
            Some(wait) => match messages.recv_timeout(wait) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match messages.recv() {
                Ok(message) => Some(message),
                Err(_) => return,
            },
        };
        // Take in all that is queued, so that only the newest state is drawn.
        // A pane reports `Dirty` once per copy, so this ends.
        for message in message.into_iter().chain(messages.try_iter()) {
            if !worker.handle(message) {
                return;
            }
        }
        let now = Instant::now();
        if worker.pacer.wait(now).is_some_and(|wait| wait.is_zero()) {
            worker.draw(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use super::*;
    use crate::layout::{Width, Workspace};
    use crate::term::testing::Host;
    use crate::term::{Cell, Snapshot};

    const TIMEOUT: Duration = Duration::from_secs(10);
    /// Long enough for a frame that should not come.
    const QUIET: Duration = Duration::from_millis(100);
    const PANE: PaneId = PaneId(0);
    const VIEW: Size = Size { cols: 20, rows: 1 };

    /// Fills the screen with the letter last sent to it.
    struct Fake {
        letters: Receiver<char>,
        letter: char,
    }

    impl Screen for Fake {
        fn snapshot(&mut self, into: &mut Snapshot) {
            self.letter = self.letters.try_iter().last().unwrap_or(self.letter);
            let cell = Cell {
                ch: self.letter,
                ..Cell::default()
            };
            into.size = Size { cols: 9, rows: 1 };
            into.cells.clear();
            into.cells.resize(9, cell);
        }

        fn resize(&mut self, _: Size) {}

        fn scroll(&mut self, _: Scroll) {
            self.letter = 's';
        }

        fn search(&mut self, text: &str) {
            self.letter = text.chars().next().unwrap_or(self.letter);
        }
    }

    struct Rig {
        render: Sender<RenderMsg>,
        letters: Sender<char>,
        thread: JoinHandle<()>,
    }

    impl Rig {
        /// A running thread with one pane in view.
        fn new() -> Self {
            Self::sliding(Duration::ZERO)
        }

        fn sliding(animation: Duration) -> Self {
            let (render, messages) = channel();
            let (letters, fake) = channel();
            let thread = thread::spawn(move || run(messages, animation, true, Color::Default));
            let mut ws = Workspace::new(VIEW.cols, VIEW.rows);
            ws.open(PANE, Width::Half);
            let screen = Fake {
                letters: fake,
                letter: 'a',
            };
            let rig = Self {
                render,
                letters,
                thread,
            };
            rig.send(RenderMsg::Open(PANE, Box::new(screen)));
            rig.send(RenderMsg::Scene(Box::new(Scene::from(&ws))));
            rig
        }

        fn send(&self, message: RenderMsg) {
            self.render.send(message).unwrap();
        }

        fn attach(&self, id: u64) -> Receiver<ToClient> {
            let (sender, client) = channel();
            self.send(RenderMsg::Attach(ClientId(id), sender));
            client
        }

        /// Changes what the pane shows.
        fn show(&self, letter: char) {
            self.letters.send(letter).unwrap();
            self.send(RenderMsg::Dirty(PANE));
        }
    }

    fn frame(client: &Receiver<ToClient>) -> String {
        match client.recv_timeout(TIMEOUT).expect("no frame") {
            ToClient::Frame(bytes) => String::from_utf8(bytes).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn no_second_frame_before_an_ack_then_only_the_newest() {
        let rig = Rig::new();
        let client = rig.attach(1);
        assert!(frame(&client).contains("aaaaaaaaa"));

        rig.show('b');
        rig.show('c');
        // Another client's ack does not count.
        rig.send(RenderMsg::Ack(ClientId(0)));
        assert_eq!(client.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

        rig.send(RenderMsg::Ack(ClientId(1)));
        let next = frame(&client);
        assert!(next.contains("ccccccccc") && !next.contains('b'));
    }

    #[test]
    fn a_new_client_replaces_the_old_and_gets_a_full_frame() {
        let rig = Rig::new();
        let old = rig.attach(1);
        let first = frame(&old);
        let new = rig.attach(2);
        assert_eq!(old.recv_timeout(TIMEOUT), Ok(ToClient::Detached));
        assert_eq!(frame(&new), first);

        // A late detach from the old client changes nothing.
        rig.send(RenderMsg::Detach(ClientId(1)));
        rig.send(RenderMsg::Ack(ClientId(2)));
        rig.show('b');
        assert!(frame(&new).contains("bbbbbbbbb"));
        rig.send(RenderMsg::Detach(ClientId(2)));
        assert_eq!(new.recv_timeout(TIMEOUT), Ok(ToClient::Detached));
    }

    #[test]
    fn a_scroll_step_draws_a_frame() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.send(RenderMsg::Scroll(PANE, Scroll::LineUp));
        assert!(frame(&client).contains("sssssssss"));
    }

    #[test]
    fn a_search_draws_a_frame() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.send(RenderMsg::Search(PANE, "f".to_string()));
        assert!(frame(&client).contains("fffffffff"));
    }

    #[test]
    fn a_copy_is_sent_once() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Ack(ClientId(1)));
        // Nothing on screen changed, so the frame holds only the copy.
        rig.send(RenderMsg::Copy("hi".to_string()));
        assert_eq!(frame(&client), "\x1b]52;c;aGk=\x07");

        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.show('b');
        assert!(!frame(&client).contains("]52;"));
    }

    #[test]
    fn a_copy_waits_for_the_ack() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Copy("first".to_string()));
        rig.send(RenderMsg::Copy("hi".to_string()));
        assert_eq!(client.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

        rig.show('b');
        rig.send(RenderMsg::Ack(ClientId(1)));
        let next = frame(&client);
        assert!(next.contains("bbbbbbbbb"));
        // After what was painted, and only the last one.
        assert!(next.ends_with("\x1b]52;c;aGk=\x07"));
        assert_eq!(next.matches("]52;").count(), 1);
    }

    #[test]
    fn a_copy_without_a_client_is_dropped() {
        let rig = Rig::new();
        rig.send(RenderMsg::Copy("hi".to_string()));
        let client = rig.attach(1);
        assert!(!frame(&client).contains("]52;"));
    }

    #[test]
    fn a_copy_too_long_is_dropped() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.send(RenderMsg::Copy("a".repeat(MAX_COPY + 1)));
        assert_eq!(client.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));
        rig.send(RenderMsg::Copy("a".repeat(MAX_COPY)));
        assert!(frame(&client).starts_with("\x1b]52;c;"));
    }

    #[test]
    fn exit_tells_the_client_and_ends_the_thread() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Exit);
        assert_eq!(client.recv_timeout(TIMEOUT), Ok(ToClient::Exited));
        rig.thread.join().unwrap();
    }

    #[test]
    fn a_client_that_is_gone_is_dropped() {
        let rig = Rig::new();
        drop(rig.attach(1));
        let client = rig.attach(2);
        assert!(frame(&client).contains("aaaaaaaaa"));
    }

    /// Attaches to a rig whose strip has three columns, then focuses the first,
    /// which slides it. Returns the client, its terminal as it was before and
    /// what it should show in the end.
    fn start_slide(rig: &Rig) -> (Receiver<ToClient>, Host, Snapshot) {
        let mut ws = Workspace::new(VIEW.cols, VIEW.rows);
        for pane in [PANE, PaneId(1), PaneId(2)] {
            ws.open(pane, Width::Half);
        }
        rig.send(RenderMsg::Scene(Box::new(Scene::from(&ws))));
        let client = rig.attach(1);
        let mut host = Host::new(VIEW);
        host.feed(frame(&client).as_bytes());

        ws.focus_left();
        ws.focus_left();
        let end = Scene::from(&ws);
        let mut still = Painter::default();
        let (_, letters) = channel();
        let screen = Fake {
            letters,
            letter: 'a',
        };
        still.open(PANE, Box::new(screen));
        still.set_scene(end.clone(), Instant::now());
        let mut bytes = Vec::new();
        still.paint(Instant::now(), &mut bytes);
        let mut want = Host::new(VIEW);
        want.feed(&bytes);

        rig.send(RenderMsg::Scene(Box::new(end)));
        rig.send(RenderMsg::Ack(ClientId(1)));
        (client, host, want.snapshot())
    }

    #[test]
    fn draws_until_the_slide_ends_and_then_stops() {
        let rig = Rig::sliding(Duration::from_millis(200));
        let (client, mut host, want) = start_slide(&rig);
        let mut frames = 0;
        while let Ok(ToClient::Frame(bytes)) = client.recv_timeout(QUIET) {
            host.feed(&bytes);
            frames += 1;
            rig.send(RenderMsg::Ack(ClientId(1)));
        }
        assert!(frames > 1, "{frames}");
        assert_eq!(host.snapshot(), want);
    }

    #[test]
    fn a_late_ack_skips_to_the_end() {
        let duration = Duration::from_millis(100);
        let rig = Rig::sliding(duration);
        let (client, mut host, want) = start_slide(&rig);
        host.feed(frame(&client).as_bytes());
        thread::sleep(2 * duration);
        rig.send(RenderMsg::Ack(ClientId(1)));
        host.feed(frame(&client).as_bytes());
        assert_eq!(host.snapshot(), want);
        rig.send(RenderMsg::Ack(ClientId(1)));
        assert_eq!(client.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));
    }
}
