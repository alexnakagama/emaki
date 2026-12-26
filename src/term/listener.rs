//! Receives the backend's events. They arrive on the pane thread, often with
//! the terminal locked, so nothing here may block.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoopSender, Msg};
use alacritty_terminal::term::ClipboardType;
use alacritty_terminal::vte::ansi::{NamedColor, Rgb as TermRgb};

use super::graphics::SharedImages;
use super::screen::window_size;
use super::{CellSize, ColourId, Colours, MouseModes, PaneEvent, Size};

/// The owner's callback. It runs under the same rule: it must not block.
pub(super) type OnEvent = Arc<dyn Fn(PaneEvent) + Send + Sync>;

/// How long a query waits for its colour. A later reply would reach the program
/// as if typed.
const PATIENCE: Duration = Duration::from_secs(1);

/// The most queries that wait at once.
const WAITING: usize = 64;

/// Writes the reply to a query, given the colour.
type Format = Arc<dyn Fn(TermRgb) -> String + Send + Sync>;

/// The colours known, and the queries that wait for one.
#[derive(Default)]
struct Queries {
    colours: Colours,
    pending: Vec<(ColourId, Format, Instant)>,
}

impl Queries {
    /// The reply to a query, or `None` after keeping it for later.
    fn ask(&mut self, id: ColourId, format: Format, now: Instant) -> Option<String> {
        if let Some(colour) = self.colours.get(id) {
            return Some(reply(&format, colour));
        }
        self.expire(now);
        if self.pending.len() < WAITING {
            self.pending.push((id, format, now));
        }
        None
    }

    /// Takes new colours and returns the replies that waited for them.
    fn set(&mut self, colours: &Colours, now: Instant) -> Vec<String> {
        self.colours = colours.clone();
        self.expire(now);
        let mut replies = Vec::new();
        self.pending.retain(|(id, format, _)| {
            let Some(colour) = colours.get(*id) else {
                return true;
            };
            replies.push(reply(format, colour));
            false
        });
        replies
    }

    /// Drops the queries that have waited too long.
    fn expire(&mut self, now: Instant) {
        self.pending
            .retain(|(_, _, asked)| now.duration_since(*asked) < PATIENCE);
    }
}

fn reply(format: &Format, colour: super::Rgb) -> String {
    let super::Rgb { r, g, b } = colour;
    format(TermRgb { r, g, b })
}

/// The pane's size and the size of its cells.
#[derive(Clone, Copy, Default)]
struct Geometry {
    size: Size,
    cell: CellSize,
}

impl Geometry {
    fn window_size(self) -> WindowSize {
        window_size(self.size, self.cell)
    }

    /// The reply to a query for the size in pixels, or `None` if it is unknown
    /// or does not fit what the backend multiplies it in.
    fn answer(self, format: &dyn Fn(WindowSize) -> String) -> Option<String> {
        let Self { size, cell } = self;
        if cell.width == 0 || cell.height == 0 {
            return None;
        }
        size.cols.checked_mul(cell.width)?;
        size.rows.checked_mul(cell.height)?;
        Some(format(self.window_size()))
    }
}

/// The colour the backend means by an index, if it is one we answer for.
fn colour_id(index: usize) -> Option<ColourId> {
    const FOREGROUND: usize = NamedColor::Foreground as usize;
    const BACKGROUND: usize = NamedColor::Background as usize;
    const CURSOR: usize = NamedColor::Cursor as usize;
    match index {
        FOREGROUND => Some(ColourId::Foreground),
        BACKGROUND => Some(ColourId::Background),
        CURSOR => Some(ColourId::Cursor),
        _ => u8::try_from(index).ok().map(ColourId::Palette),
    }
}

#[derive(Clone)]
pub(super) struct Listener {
    on_event: OnEvent,
    /// Set from a `Dirty` until the next snapshot, so a flood queues only one.
    dirty: Arc<AtomicBool>,
    /// Set from a `Bell` until the owner has heard it, so a flood queues only one.
    rung: Arc<AtomicBool>,
    /// Set while the owner waits to be told of output.
    watched: Arc<AtomicBool>,
    /// Whether the program asked for bracketed paste, as of the last snapshot.
    bracketed: Arc<AtomicBool>,
    /// Whether the program asked for focus reports, as of the last snapshot.
    focus_events: Arc<AtomicBool>,
    /// Whether images work, without which graphics commands get no reply.
    graphics: Arc<AtomicBool>,
    /// Never held while taking the terminal lock, so the owner may take it.
    queries: Arc<Mutex<Queries>>,
    /// Never held while taking the terminal lock, as with `queries`.
    geometry: Arc<Mutex<Geometry>>,
    /// Empty until the event loop exists, which needs the listener first.
    sender: Arc<OnceLock<EventLoopSender>>,
}

impl Listener {
    pub(super) fn new(on_event: OnEvent) -> Self {
        Self {
            on_event,
            dirty: Arc::default(),
            rung: Arc::default(),
            watched: Arc::default(),
            bracketed: Arc::default(),
            focus_events: Arc::default(),
            graphics: Arc::default(),
            queries: Arc::default(),
            geometry: Arc::default(),
            sender: Arc::default(),
        }
    }

    /// The flag to clear before reading the screen.
    pub(super) fn dirty(&self) -> Arc<AtomicBool> {
        self.dirty.clone()
    }

    /// The flag to clear once a bell is handled.
    pub(super) fn rung(&self) -> Arc<AtomicBool> {
        self.rung.clone()
    }

    /// The flag to set to hear of the next output.
    pub(super) fn watched(&self) -> Arc<AtomicBool> {
        self.watched.clone()
    }

    /// The flag a snapshot refreshes and a paste reads.
    pub(super) fn bracketed(&self) -> Arc<AtomicBool> {
        self.bracketed.clone()
    }

    /// The flag a snapshot refreshes and a focus report reads.
    pub(super) fn focus_events(&self) -> Arc<AtomicBool> {
        self.focus_events.clone()
    }

    /// Tells the owner the mouse modes changed. It must not be called with the
    /// terminal locked.
    pub(super) fn mouse(&self, modes: MouseModes) {
        (self.on_event)(PaneEvent::Mouse(modes));
    }

    /// Where replies to the program are written.
    pub(super) fn sender(&self) -> &OnceLock<EventLoopSender> {
        &self.sender
    }

    /// Whether to reply to graphics commands from now on.
    pub(super) fn set_graphics(&self, supported: bool) {
        self.graphics.store(supported, Ordering::Release);
    }

    /// Acts on a graphics command. It is called between reads of the PTY, so
    /// the reply precedes those to what follows the command.
    pub(super) fn command(&self, images: &SharedImages, body: &[u8]) {
        let mut images = images.lock().unwrap_or_else(PoisonError::into_inner);
        let reply = images.command(body, self.graphics.load(Ordering::Acquire));
        drop(images);
        if let Some(reply) = reply {
            self.reply(reply);
        }
        // The backend may have parsed nothing, and then says nothing.
        self.send_event(Event::Wakeup);
    }

    /// Answers colour queries from `colours` from now on, and those waiting.
    pub(super) fn set_colours(&self, colours: &Colours) {
        // Held while sending, so a later query is not answered first.
        let mut queries = self.queries();
        for reply in queries.set(colours, Instant::now()) {
            self.reply(reply);
        }
    }

    /// Tells the PTY the pane's new size.
    pub(super) fn resize(&self, size: Size) {
        // Held while sending, as the size and the cell come from two threads.
        let mut geometry = self.geometry();
        geometry.size = size;
        self.send_size(*geometry);
    }

    /// Tells the PTY the new size of a cell, if it is one.
    pub(super) fn set_cell(&self, cell: CellSize) {
        let mut geometry = self.geometry();
        if geometry.cell != cell {
            geometry.cell = cell;
            self.send_size(*geometry);
        }
    }

    fn send_size(&self, geometry: Geometry) {
        // Absent only without a PTY; a failed send means the pane is gone.
        if let Some(sender) = self.sender.get() {
            let _ = sender.send(Msg::Resize(geometry.window_size()));
        }
    }

    fn geometry(&self) -> MutexGuard<'_, Geometry> {
        self.geometry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn queries(&self) -> MutexGuard<'_, Queries> {
        self.queries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn reply(&self, text: String) {
        // The backend hangs on an empty write.
        if text.is_empty() {
            return;
        }
        if let Some(sender) = self.sender.get() {
            // Fails only once the pane is gone, when no one is reading.
            let _ = sender.send(Msg::Input(text.into_bytes().into()));
        }
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => {
                if !self.dirty.swap(true, Ordering::AcqRel) {
                    (self.on_event)(PaneEvent::Dirty);
                }
                // Not under `dirty`, which stays set until a snapshot is taken.
                if self.watched.swap(false, Ordering::AcqRel) {
                    (self.on_event)(PaneEvent::Activity);
                }
            }
            Event::Title(title) => (self.on_event)(PaneEvent::Title(Some(title))),
            Event::ResetTitle => (self.on_event)(PaneEvent::Title(None)),
            Event::Bell => {
                if !self.rung.swap(true, Ordering::AcqRel) {
                    (self.on_event)(PaneEvent::Bell);
                }
            }
            // The primary selection is not forwarded.
            Event::ClipboardStore(ClipboardType::Clipboard, text) => {
                (self.on_event)(PaneEvent::Copy(text));
            }
            Event::PtyWrite(text) => self.reply(text),
            Event::ColorRequest(index, format) => {
                if let Some(id) = colour_id(index) {
                    let mut queries = self.queries();
                    if let Some(reply) = queries.ask(id, format, Instant::now()) {
                        self.reply(reply);
                    }
                }
            }
            Event::TextAreaSizeRequest(format) => {
                if let Some(reply) = self.geometry().answer(&*format) {
                    self.reply(reply);
                }
            }
            // `Exited` comes from the PTY wrapper; the rest is not supported yet.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use super::*;

    fn listener() -> (Listener, Receiver<PaneEvent>) {
        let (tx, rx) = channel();
        let on_event: OnEvent = Arc::new(move |event| tx.send(event).unwrap());
        (Listener::new(on_event), rx)
    }

    #[test]
    fn dirty_is_sent_once_until_cleared() {
        let (listener, rx) = listener();
        listener.send_event(Event::Wakeup);
        listener.clone().send_event(Event::Wakeup);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [PaneEvent::Dirty]);

        listener.dirty().store(false, Ordering::Release);
        listener.send_event(Event::Wakeup);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [PaneEvent::Dirty]);
    }

    #[test]
    fn a_bell_is_sent_once_until_heard() {
        let (listener, rx) = listener();
        listener.send_event(Event::Bell);
        listener.clone().send_event(Event::Bell);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [PaneEvent::Bell]);

        listener.rung().store(false, Ordering::Release);
        listener.send_event(Event::Bell);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [PaneEvent::Bell]);
    }

    #[test]
    fn activity_is_sent_once_per_watch_even_while_dirty() {
        let (listener, rx) = listener();
        listener.send_event(Event::Wakeup);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [PaneEvent::Dirty]);

        listener.watched().store(true, Ordering::Release);
        listener.send_event(Event::Wakeup);
        listener.clone().send_event(Event::Wakeup);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [PaneEvent::Activity]);
    }

    #[test]
    fn title_and_bell_are_forwarded() {
        let (listener, rx) = listener();
        listener.send_event(Event::Title("vim".into()));
        listener.send_event(Event::ResetTitle);
        listener.send_event(Event::Bell);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [
                PaneEvent::Title(Some("vim".into())),
                PaneEvent::Title(None),
                PaneEvent::Bell,
            ]
        );
    }

    #[test]
    fn only_clipboard_copies_are_forwarded() {
        let (listener, rx) = listener();
        listener.send_event(Event::ClipboardStore(ClipboardType::Selection, "p".into()));
        listener.send_event(Event::ClipboardStore(ClipboardType::Clipboard, "c".into()));
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [PaneEvent::Copy("c".into())]
        );
    }

    fn format() -> Format {
        Arc::new(|colour| format!("{},{},{}", colour.r, colour.g, colour.b))
    }

    fn foreground() -> Colours {
        let mut colours = Colours::default();
        colours.set(ColourId::Foreground, super::super::Rgb { r: 1, g: 2, b: 3 });
        colours
    }

    #[test]
    fn indexes_name_colours() {
        assert_eq!(colour_id(0), Some(ColourId::Palette(0)));
        assert_eq!(colour_id(255), Some(ColourId::Palette(255)));
        assert_eq!(colour_id(256), Some(ColourId::Foreground));
        assert_eq!(colour_id(257), Some(ColourId::Background));
        assert_eq!(colour_id(258), Some(ColourId::Cursor));
        assert_eq!(colour_id(259), None);
    }

    #[test]
    fn a_query_waits_for_its_colour_but_not_long() {
        let asked = Instant::now();
        let just_in_time = asked + PATIENCE - Duration::from_millis(1);
        for (now, wanted) in [(just_in_time, vec!["1,2,3"]), (asked + PATIENCE, vec![])] {
            let mut queries = Queries::default();
            assert_eq!(queries.ask(ColourId::Foreground, format(), asked), None);
            assert_eq!(queries.set(&foreground(), now), wanted);
            assert!(queries.pending.is_empty());
        }
    }

    #[test]
    fn only_so_many_queries_wait() {
        let now = Instant::now();
        let mut queries = Queries::default();
        for _ in 0..WAITING + 1 {
            queries.ask(ColourId::Foreground, format(), now);
        }
        assert_eq!(queries.set(&foreground(), now).len(), WAITING);
    }

    #[test]
    fn the_size_in_pixels_is_answered_only_if_known_and_it_fits() {
        let format = |size: WindowSize| {
            let height = size.num_lines * size.cell_height;
            let width = size.num_cols * size.cell_width;
            format!("{height};{width}")
        };
        let size = Size { cols: 80, rows: 24 };
        for (width, height, wanted) in [
            (10, 20, Some("480;800")),
            (0, 20, None),
            (10, 0, None),
            (820, 20, None),
            (10, 2731, None),
        ] {
            let cell = CellSize { width, height };
            let answer = Geometry { size, cell }.answer(&format);
            assert_eq!(answer.as_deref(), wanted, "{cell:?}");
        }
    }

    #[test]
    fn a_reply_before_the_loop_exists_is_dropped() {
        let (listener, rx) = listener();
        listener.send_event(Event::PtyWrite("\x1b[0n".into()));
        assert_eq!(rx.try_iter().count(), 0);
    }
}
