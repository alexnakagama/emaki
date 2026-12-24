//! The sideways slide of the strip when its view moves: how far it goes and
//! where it is at a given time. Pure: it is given the time.

use std::time::{Duration, Instant};

use super::Scene;

/// One offset for the whole strip, shrinking to 0.
#[derive(Debug, Clone, Copy)]
pub struct Slide {
    from: i32,
    start: Instant,
    duration: Duration,
}

impl Slide {
    /// `None` if there is nothing to slide or no time to do it in.
    pub fn new(from: i32, start: Instant, duration: Duration) -> Option<Slide> {
        (from != 0 && !duration.is_zero()).then_some(Slide {
            from,
            start,
            duration,
        })
    }

    /// What to add to every `x` at `now`, easing out. `None` once that is 0.
    pub fn offset(&self, now: Instant) -> Option<i32> {
        let elapsed = now.saturating_duration_since(self.start);
        let left = 1.0 - (elapsed.as_secs_f64() / self.duration.as_secs_f64()).min(1.0);
        let offset = (f64::from(self.from) * left.powi(3)).round() as i32;
        (offset != 0).then_some(offset)
    }
}

/// How far the strip moved on screen from `old` to `new`, as what brings `new`
/// back to where `old` was. It is taken from a pane focused in one of them and
/// present in both. `None` means the change is not a movement: jump.
pub fn distance(old: &Scene, new: &Scene) -> Option<i32> {
    if old.workspace != new.workspace || old.view != new.view {
        return None;
    }
    let anchored = |from: &Scene, to: &Scene| {
        let focused = from.panes.iter().find(|pane| pane.focused)?;
        let other = to.panes.iter().find(|pane| pane.pane == focused.pane)?;
        Some((*focused, *other))
    };
    let (was, is) = anchored(old, new).or_else(|| anchored(new, old).map(|(is, was)| (was, is)))?;
    Some(was.x.saturating_sub(is.x))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{PaneId, Width, Workspace, Workspaces};

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn nothing_to_slide() {
        let now = Instant::now();
        assert!(Slide::new(0, now, 150 * MS).is_none());
        assert!(Slide::new(40, now, Duration::ZERO).is_none());
    }

    #[test]
    fn shrinks_steadily_to_the_end() {
        let start = Instant::now();
        for from in [40, -40] {
            let slide = Slide::new(from, start, 150 * MS).unwrap();
            assert_eq!(slide.offset(start), Some(from));
            assert_eq!(slide.offset(start + 75 * MS), Some(from / 8));
            let mut last = from.abs();
            for ms in 1..150 {
                let offset = slide.offset(start + ms * MS).unwrap_or(0);
                assert!(offset.abs() <= last && offset.signum() != -from.signum());
                last = offset.abs();
            }
            assert_eq!(slide.offset(start + 150 * MS), None);
            assert_eq!(slide.offset(start + 900 * MS), None);
        }
    }

    /// Three half-width panes in a view of 80, the last focused and the first
    /// out of view.
    fn strip() -> Workspace {
        let mut ws = Workspace::new(80, 24);
        for pane in 1..=3 {
            ws.open(PaneId(pane), Width::Half);
        }
        ws
    }

    /// The distance `change` moves the strip.
    fn moved(ws: &mut Workspace, change: impl FnOnce(&mut Workspace)) -> Option<i32> {
        let old = Scene::from(&*ws);
        change(ws);
        distance(&old, &Scene::from(&*ws))
    }

    #[test]
    fn focus_moves_the_strip_only_if_the_view_scrolls() {
        let mut ws = strip();
        assert_eq!(moved(&mut ws, |ws| assert!(ws.focus_left())), Some(0));
        // The first column has no separator, so one cell less than a column.
        assert_eq!(moved(&mut ws, |ws| assert!(ws.focus_left())), Some(-39));
        assert_eq!(moved(&mut ws, |ws| assert!(ws.focus_right())), Some(0));
        assert_eq!(moved(&mut ws, |ws| assert!(ws.focus_right())), Some(39));
    }

    #[test]
    fn opening_and_closing_the_focused_column() {
        let mut ws = strip();
        let open = |ws: &mut Workspace| assert!(ws.open(PaneId(4), Width::Half));
        assert_eq!(moved(&mut ws, open), Some(40));
        let close = |ws: &mut Workspace| assert!(ws.close(PaneId(4)));
        assert_eq!(moved(&mut ws, close), Some(-40));
    }

    #[test]
    fn closing_to_the_left_moves_nothing() {
        let mut ws = strip();
        ws.open(PaneId(4), Width::Half);
        let close = |ws: &mut Workspace| assert!(ws.close(PaneId(1)));
        assert_eq!(moved(&mut ws, close), Some(0));
    }

    #[test]
    fn jumps_to_another_workspace_or_view_size() {
        let mut all = Workspaces::new(80, 24);
        all.change(|ws| ws.open(PaneId(1), Width::Half));
        all.change(|ws| ws.open(PaneId(2), Width::Half));
        let old = Scene::from(all.active());
        assert!(all.move_column_down());
        assert_eq!(distance(&old, &Scene::from(all.active())), None);

        let mut ws = strip();
        assert_eq!(moved(&mut ws, |ws| ws.set_view(100, 24)), None);
    }

    #[test]
    fn jumps_without_an_anchor() {
        let mut ws = Workspace::new(80, 24);
        let open = |ws: &mut Workspace| assert!(ws.open(PaneId(1), Width::Half));
        assert_eq!(moved(&mut ws, open), None);
    }
}
