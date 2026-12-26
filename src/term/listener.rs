//! Receives the backend's events. They arrive on the pane thread, often with
//! the terminal locked, so nothing here may block.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::event_loop::{EventLoopSender, Msg};
use alacritty_terminal::term::ClipboardType;

use super::{MouseModes, PaneEvent};

/// The owner's callback. It runs under the same rule: it must not block.
pub(super) type OnEvent = Arc<dyn Fn(PaneEvent) + Send + Sync>;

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

    /// Tells the owner the mouse modes changed. It must not be called with the
    /// terminal locked.
    pub(super) fn mouse(&self, modes: MouseModes) {
        (self.on_event)(PaneEvent::Mouse(modes));
    }

    /// Where replies to the program are written.
    pub(super) fn sender(&self) -> &OnceLock<EventLoopSender> {
        &self.sender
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
            Event::PtyWrite(text) if !text.is_empty() => {
                if let Some(sender) = self.sender.get() {
                    // Fails only once the pane is gone, when no one is reading.
                    let _ = sender.send(Msg::Input(text.into_bytes().into()));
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

    #[test]
    fn a_reply_before_the_loop_exists_is_dropped() {
        let (listener, rx) = listener();
        listener.send_event(Event::PtyWrite("\x1b[0n".into()));
        assert_eq!(rx.try_iter().count(), 0);
    }
}
