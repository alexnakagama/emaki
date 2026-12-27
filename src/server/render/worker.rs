//! The render thread: the only one that locks terminals, and the one that sends
//! the clients everything they get.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use super::painter::Painter;
use super::viewer::Viewer;
use super::{Scene, Theme};
use crate::layout::PaneId;
use crate::term::{Highlight, Screen, Scroll, Size};

/// The longest text forwarded to a clipboard. One much longer would not fit in
/// a frame the client accepts.
const MAX_COPY: usize = 4 << 20;

/// Tells one client from the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientId(pub(in crate::server) u64);

/// What a client is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToClient {
    /// Bytes for the client's terminal. Ack them to get the next frame.
    Frame(Vec<u8>),
    /// The client was let go.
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
    /// Text for the active client's clipboard.
    Copy(String),
    /// A pane rang, for the clients' terminals to ring too.
    Bell,
    Scene(Box<Scene>),
    /// The settings changed.
    Configure {
        mouse: bool,
        theme: Theme,
        animation: Duration,
        highlight: Highlight,
    },
    /// A client with a terminal of this size joined, and is the active one.
    Attach(ClientId, Size, Sender<ToClient>),
    /// A client's terminal changed size.
    ClientSize(ClientId, Size),
    /// Another client became the active one.
    Active(ClientId),
    /// Whether a client's terminal shows images.
    Graphics(ClientId, bool),
    Detach(ClientId),
    Ack(ClientId),
    Exit,
}

#[derive(Default)]
struct Worker {
    painter: Painter,
    viewers: Vec<Viewer>,
    /// The client that copied text goes to.
    active: Option<ClientId>,
}

impl Worker {
    /// Returns `false` once the thread should end.
    fn handle(&mut self, message: RenderMsg) -> bool {
        match message {
            RenderMsg::Open(pane, screen) => {
                self.painter.open(pane, screen);
                self.request();
            }
            RenderMsg::Close(pane) => {
                self.painter.close(pane);
                self.request();
            }
            RenderMsg::Resize(pane, size) => {
                self.painter.resize(pane, size);
                self.request();
            }
            RenderMsg::Scroll(pane, scroll) => {
                self.painter.scroll(pane, scroll);
                self.request();
            }
            RenderMsg::Search(pane, text) => {
                self.painter.search(pane, &text);
                self.request();
            }
            RenderMsg::Dirty(pane) => {
                if self.painter.dirty(pane) {
                    self.request();
                }
            }
            RenderMsg::Copy(text) => {
                if let Some(id) = self.active
                    && let Some(viewer) = self.viewer(id)
                    && text.len() <= MAX_COPY
                {
                    viewer.copied = Some(text);
                    viewer.pacer.request();
                }
            }
            RenderMsg::Bell => {
                for viewer in &mut self.viewers {
                    viewer.rung = true;
                    viewer.pacer.request();
                }
            }
            RenderMsg::Scene(scene) => {
                self.painter.set_scene(*scene);
                self.request();
            }
            RenderMsg::Configure {
                mouse,
                theme,
                animation,
                highlight,
            } => {
                self.painter.configure(mouse, theme, animation, highlight);
                self.request();
            }
            RenderMsg::Attach(id, size, sender) => {
                // With none, nothing on screen is there to slide from.
                if self.viewers.is_empty() {
                    self.painter.reset();
                }
                self.viewers.push(Viewer::new(id, size, sender));
                self.active = Some(id);
            }
            RenderMsg::ClientSize(id, size) => {
                if let Some(viewer) = self.viewer(id) {
                    viewer.size = size;
                    viewer.pacer.request();
                }
            }
            RenderMsg::Active(id) => self.active = Some(id),
            RenderMsg::Graphics(id, supported) => {
                if let Some(viewer) = self.viewer(id) {
                    viewer.graphics = supported;
                    viewer.pacer.request();
                }
            }
            RenderMsg::Detach(id) => {
                if let Some(at) = self.viewers.iter().position(|viewer| viewer.id == id) {
                    let_go(self.viewers.remove(at), ToClient::Detached);
                }
            }
            RenderMsg::Ack(id) => {
                if let Some(viewer) = self.viewer(id) {
                    viewer.pacer.acked();
                }
            }
            RenderMsg::Exit => {
                for viewer in self.viewers.drain(..) {
                    let_go(viewer, ToClient::Exited);
                }
                return false;
            }
        }
        true
    }

    fn viewer(&mut self, id: ClientId) -> Option<&mut Viewer> {
        self.viewers.iter_mut().find(|viewer| viewer.id == id)
    }

    /// Asks for a frame for every client, as what they show changed.
    fn request(&mut self) {
        for viewer in &mut self.viewers {
            viewer.pacer.request();
        }
    }

    /// How long until the first client is due a frame; see `Pacer::wait`.
    fn wait(&self, now: Instant) -> Option<Duration> {
        let waits = self.viewers.iter();
        waits.filter_map(|viewer| viewer.pacer.wait(now)).min()
    }

    /// Composes one frame and sends it to the clients due one.
    fn draw(&mut self, now: Instant) {
        if !self.wait(now).is_some_and(|wait| wait.is_zero()) {
            return;
        }
        let frame = self.painter.paint(now);
        let mut drawn = Vec::new();
        self.viewers.retain_mut(|viewer| {
            if !viewer.pacer.wait(now).is_some_and(|wait| wait.is_zero()) {
                return true;
            }
            drawn.push(viewer.id);
            viewer.send(frame, now)
        });
        if self.painter.sliding() {
            for id in drawn {
                if let Some(viewer) = self.viewer(id) {
                    viewer.pacer.request();
                }
            }
        }
    }
}

/// Takes the images back from a client's terminal and tells it why it is
/// dropped.
fn let_go(mut viewer: Viewer, last: ToClient) {
    let mut bytes = Vec::new();
    viewer.uploads.clear(&mut bytes);
    if !bytes.is_empty() {
        let _ = viewer.sender.send(ToClient::Frame(bytes));
    }
    // It may be gone already.
    let _ = viewer.sender.send(last);
}

/// Handles messages and draws until told to exit, or until no one can send.
/// `mouse` is whether the client's terminal is asked to report the mouse, and
/// `theme` colours what is drawn around the panes. `animation` is how long a
/// switch of workspace takes to slide; zero means it jumps.
pub(in crate::server) fn run(
    messages: Receiver<RenderMsg>,
    mouse: bool,
    theme: Theme,
    animation: Duration,
) {
    let mut worker = Worker {
        painter: Painter::new(mouse, theme, animation),
        ..Worker::default()
    };
    loop {
        // Without a client nothing is copied or drawn.
        let wait = worker.wait(Instant::now());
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
        worker.draw(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::channel;
    use std::thread::{self, JoinHandle};

    use super::*;
    use crate::layout::{Workspace, Workspaces};
    use crate::term::testing::Host;
    use crate::term::{Cell, Image, ImageCell, Snapshot, VirtualPlacement};

    const TIMEOUT: Duration = Duration::from_secs(10);
    /// Long enough for a frame that should not come.
    const QUIET: Duration = Duration::from_millis(100);
    const PANE: PaneId = PaneId(0);
    const VIEW: Size = Size { cols: 20, rows: 1 };

    /// Fills the screen with the letter last sent to it. After an `I` the first
    /// cell shows an image.
    struct Fake {
        letters: Receiver<char>,
        letter: char,
        image: Arc<Image>,
    }

    fn image() -> Arc<Image> {
        Arc::new(Image {
            id: 7,
            format: 100,
            width: 0,
            height: 0,
            zlib: false,
            data: b"abcd".to_vec(),
        })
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
            if self.letter == 'I' {
                into.cells[0].image = Some(ImageCell {
                    image: self.image.clone(),
                    placement: VirtualPlacement {
                        id: 0,
                        cols: 1,
                        rows: 1,
                    },
                    row: 0,
                    col: 0,
                });
            }
        }

        fn resize(&mut self, _: Size) {}

        fn scroll(&mut self, _: Scroll) {
            self.letter = 's';
        }

        fn search(&mut self, text: &str) {
            self.letter = text.chars().next().unwrap_or(self.letter);
        }

        fn set_highlight(&mut self, _: Highlight) {}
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
            let thread = thread::spawn(move || run(messages, true, Theme::default(), animation));
            let mut ws = Workspace::new(VIEW.cols, VIEW.rows);
            ws.open(PANE);
            let screen = Fake {
                letters: fake,
                letter: 'a',
                image: image(),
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
            self.attach_sized(id, VIEW)
        }

        fn attach_sized(&self, id: u64, size: Size) -> Receiver<ToClient> {
            let (sender, client) = channel();
            self.send(RenderMsg::Attach(ClientId(id), size, sender));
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
    fn a_second_client_joins_and_gets_a_full_frame() {
        let rig = Rig::new();
        let old = rig.attach(1);
        let first = frame(&old);
        let new = rig.attach(2);
        assert_eq!(frame(&new), first);
        assert_eq!(old.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

        rig.send(RenderMsg::Detach(ClientId(1)));
        assert_eq!(old.recv_timeout(TIMEOUT), Ok(ToClient::Detached));
        rig.send(RenderMsg::Ack(ClientId(2)));
        rig.show('b');
        assert!(frame(&new).contains("bbbbbbbbb"));
    }

    #[test]
    fn a_client_that_never_acks_does_not_stop_another() {
        let rig = Rig::new();
        let slow = rig.attach(1);
        let fast = rig.attach(2);
        frame(&slow);
        frame(&fast);
        for letter in ['b', 'c'] {
            rig.send(RenderMsg::Ack(ClientId(2)));
            rig.show(letter);
            assert!(frame(&fast).contains(letter));
        }
        assert_eq!(slow.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));
        rig.send(RenderMsg::Ack(ClientId(1)));
        assert!(frame(&slow).contains("ccccccccc"));
    }

    #[test]
    fn each_client_gets_frames_of_its_size() {
        let rig = Rig::new();
        let small = rig.attach_sized(1, Size { cols: 4, rows: 1 });
        let large = rig.attach(2);
        let got = frame(&small);
        assert!(got.contains("aaaa") && !got.contains("aaaaa"));
        assert!(frame(&large).contains("aaaaaaaaa"));

        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.send(RenderMsg::ClientSize(ClientId(1), VIEW));
        assert!(frame(&small).contains("aaaaaaaaa"));
    }

    #[test]
    fn a_copy_goes_to_the_active_client_and_a_bell_to_all() {
        let rig = Rig::new();
        let first = rig.attach(1);
        let second = rig.attach(2);
        frame(&first);
        frame(&second);
        let ack = || {
            rig.send(RenderMsg::Ack(ClientId(1)));
            rig.send(RenderMsg::Ack(ClientId(2)));
        };

        ack();
        rig.send(RenderMsg::Copy("hi".to_string()));
        assert_eq!(frame(&second), "\x1b]52;c;aGk=\x07");
        assert_eq!(first.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

        ack();
        rig.send(RenderMsg::Active(ClientId(1)));
        rig.send(RenderMsg::Copy("hi".to_string()));
        assert_eq!(frame(&first), "\x1b]52;c;aGk=\x07");
        assert_eq!(second.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

        ack();
        rig.send(RenderMsg::Bell);
        assert_eq!(frame(&first), "\x07");
        assert_eq!(frame(&second), "\x07");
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
    fn new_settings_draw_a_frame() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.send(RenderMsg::Configure {
            mouse: false,
            theme: Theme::default(),
            animation: Duration::ZERO,
            highlight: Highlight::default(),
        });
        assert!(frame(&client).contains("\x1b[?1002l"));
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
    fn a_bell_is_sent_once() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.send(RenderMsg::Bell);
        assert_eq!(frame(&client), "\x07");

        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.show('b');
        assert!(!frame(&client).contains('\x07'));
    }

    #[test]
    fn bells_wait_for_the_ack_and_make_one() {
        let rig = Rig::new();
        let client = rig.attach(1);
        frame(&client);
        rig.send(RenderMsg::Bell);
        rig.send(RenderMsg::Bell);
        assert_eq!(client.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

        rig.show('b');
        rig.send(RenderMsg::Ack(ClientId(1)));
        let next = frame(&client);
        // After what was painted.
        assert!(next.contains("bbbbbbbbb") && next.ends_with('\x07'));
        assert_eq!(next.matches('\x07').count(), 1);
    }

    #[test]
    fn a_bell_without_a_client_is_dropped() {
        let rig = Rig::new();
        rig.send(RenderMsg::Bell);
        let client = rig.attach(1);
        assert!(!frame(&client).contains('\x07'));
    }

    #[test]
    fn exit_tells_every_client_and_ends_the_thread() {
        let rig = Rig::new();
        let client = rig.attach(1);
        let other = rig.attach(2);
        frame(&client);
        frame(&other);
        rig.send(RenderMsg::Exit);
        assert_eq!(client.recv_timeout(TIMEOUT), Ok(ToClient::Exited));
        assert_eq!(other.recv_timeout(TIMEOUT), Ok(ToClient::Exited));
        rig.thread.join().unwrap();
    }

    #[test]
    fn a_client_that_is_gone_is_dropped() {
        let rig = Rig::new();
        drop(rig.attach(1));
        let client = rig.attach(2);
        assert!(frame(&client).contains("aaaaaaaaa"));
    }

    /// Attaches, then switches up to a workspace whose pane has no screen, so
    /// is blank. Returns the client and its terminal as it was before.
    fn start_slide(rig: &Rig) -> (Receiver<ToClient>, Host) {
        let view = Size { cols: 20, rows: 4 };
        let mut all = Workspaces::new(view.cols, view.rows);
        all.change(|ws| ws.open(PaneId(1)));
        assert!(all.switch_down());
        all.change(|ws| ws.open(PANE));
        rig.send(RenderMsg::Scene(Box::new(Scene::from(all.active()))));
        let client = rig.attach_sized(1, view);
        let mut host = Host::new(view);
        host.feed(frame(&client).as_bytes());

        assert!(all.switch_up());
        rig.send(RenderMsg::Scene(Box::new(Scene::from(all.active()))));
        rig.send(RenderMsg::Ack(ClientId(1)));
        (client, host)
    }

    /// Whether nothing of the pane slid away is left on screen.
    fn is_blank(host: &mut Host) -> bool {
        let cells = host.snapshot().cells;
        cells.iter().all(|cell| cell.ch != 'a')
    }

    #[test]
    fn draws_until_the_slide_ends_and_then_stops() {
        let rig = Rig::sliding(Duration::from_millis(200));
        let (client, mut host) = start_slide(&rig);
        let mut frames = 0;
        while let Ok(ToClient::Frame(bytes)) = client.recv_timeout(QUIET) {
            host.feed(&bytes);
            frames += 1;
            rig.send(RenderMsg::Ack(ClientId(1)));
        }
        assert!(frames > 1, "{frames}");
        assert!(is_blank(&mut host));
    }

    #[test]
    fn a_late_ack_skips_to_the_end() {
        let duration = Duration::from_millis(500);
        let rig = Rig::sliding(duration);
        let (client, mut host) = start_slide(&rig);
        host.feed(frame(&client).as_bytes());
        assert!(!is_blank(&mut host));
        thread::sleep(2 * duration);
        rig.send(RenderMsg::Ack(ClientId(1)));
        host.feed(frame(&client).as_bytes());
        assert!(is_blank(&mut host));
        rig.send(RenderMsg::Ack(ClientId(1)));
        assert_eq!(client.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));
    }

    #[test]
    fn images_go_only_to_a_client_that_shows_them_and_are_taken_back() {
        let rig = Rig::new();
        let plain = rig.attach(1);
        let shows = rig.attach(2);
        frame(&plain);
        frame(&shows);
        rig.send(RenderMsg::Graphics(ClientId(2), true));
        rig.send(RenderMsg::Ack(ClientId(1)));
        rig.send(RenderMsg::Ack(ClientId(2)));
        rig.show('I');

        let got = frame(&plain);
        assert!(!got.contains("\x1b_G") && !got.contains('\u{10eeee}'));
        // The new setting alone may have drawn a frame first.
        let mut got = frame(&shows);
        if !got.contains("\x1b_G") {
            rig.send(RenderMsg::Ack(ClientId(2)));
            got = frame(&shows);
        }
        assert!(got.contains("\x1b_Ga=t,i=7,") && got.contains('\u{10eeee}'));

        rig.send(RenderMsg::Detach(ClientId(2)));
        assert_eq!(frame(&shows), "\x1b_Ga=d,d=I,i=7,q=2\x1b\\");
        assert_eq!(shows.recv_timeout(TIMEOUT), Ok(ToClient::Detached));
        rig.send(RenderMsg::Detach(ClientId(1)));
        assert_eq!(plain.recv_timeout(TIMEOUT), Ok(ToClient::Detached));
    }
}
