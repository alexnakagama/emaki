//! Decides when the next frame is drawn: after a change, once the last frame is
//! acked, and not too soon after the last draw. Pure: it is given the time.

use std::time::{Duration, Instant};

/// The least time between two draws.
const INTERVAL: Duration = Duration::from_millis(8);

#[derive(Debug, Default)]
pub struct Pacer {
    /// Something changed since the last draw.
    requested: bool,
    /// A frame was sent and not yet acked.
    unacked: bool,
    last: Option<Instant>,
}

impl Pacer {
    pub fn request(&mut self) {
        self.requested = true;
    }

    pub fn acked(&mut self) {
        self.unacked = false;
    }

    /// Forgets everything, for a new client.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// A draw happened at `now`. `sent` is false if nothing had changed, so no
    /// ack will come.
    pub fn drawn(&mut self, now: Instant, sent: bool) {
        self.requested = false;
        self.unacked = sent;
        self.last = Some(now);
    }

    /// How long until the next draw; zero means now. `None` means there is
    /// nothing to draw, or an ack is due first.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        if !self.requested || self.unacked {
            return None;
        }
        Some(self.last.map_or(Duration::ZERO, |last| {
            (last + INTERVAL).saturating_duration_since(now)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn draws_at_once_when_first_asked() {
        let now = Instant::now();
        let mut pacer = Pacer::default();
        assert_eq!(pacer.wait(now), None);
        pacer.request();
        assert_eq!(pacer.wait(now), Some(Duration::ZERO));
    }

    #[test]
    fn keeps_draws_apart() {
        let now = Instant::now();
        let mut pacer = Pacer::default();
        pacer.drawn(now, false);
        assert_eq!(pacer.wait(now), None);
        pacer.request();
        assert_eq!(pacer.wait(now + 3 * MS), Some(5 * MS));
        assert_eq!(pacer.wait(now + 9 * MS), Some(Duration::ZERO));
    }

    #[test]
    fn waits_for_the_ack() {
        let now = Instant::now();
        let mut pacer = Pacer::default();
        pacer.drawn(now, true);
        pacer.request();
        assert_eq!(pacer.wait(now + 100 * MS), None);
        pacer.acked();
        assert_eq!(pacer.wait(now + 100 * MS), Some(Duration::ZERO));
    }

    #[test]
    fn a_reset_forgets_the_missing_ack() {
        let now = Instant::now();
        let mut pacer = Pacer::default();
        pacer.drawn(now, true);
        pacer.reset();
        assert_eq!(pacer.wait(now), None);
        pacer.request();
        assert_eq!(pacer.wait(now), Some(Duration::ZERO));
    }
}
