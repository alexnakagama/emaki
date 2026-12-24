/// The width a column asks for, resolved against the view when it is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    OneThird,
    Half,
    TwoThirds,
    Full,
    Cells(u16),
}

impl Width {
    /// Cells occupied in a view `view_cols` wide, always at least 1.
    ///
    /// Presets count the 1-cell separator, so that complementary ones fit on
    /// one screen together.
    pub fn resolve(self, view_cols: u16) -> u16 {
        let view = view_cols.max(1);
        let share = |num: u32, den: u32| {
            let cells = ((u32::from(view) + 1) * num / den).saturating_sub(1);
            // At most `view`, because `num <= den`.
            cells as u16
        };
        let cells = match self {
            Width::OneThird => share(1, 3),
            Width::Half => share(1, 2),
            Width::TwoThirds => share(2, 3),
            Width::Full => view,
            Width::Cells(cells) => cells.min(view),
        };
        cells.max(1)
    }

    /// The preset after this one, wrapping from `Full` to `OneThird`. A fixed
    /// width moves to the first preset wider than it is in this view.
    pub(super) fn next_preset(self, view_cols: u16) -> Width {
        match self {
            Width::OneThird => Width::Half,
            Width::Half => Width::TwoThirds,
            Width::TwoThirds => Width::Full,
            Width::Full => Width::OneThird,
            Width::Cells(_) => {
                let current = self.resolve(view_cols);
                [Width::OneThird, Width::Half, Width::TwoThirds, Width::Full]
                    .into_iter()
                    .find(|preset| preset.resolve(view_cols) > current)
                    .unwrap_or(Width::OneThird)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve_all(view: u16) -> [u16; 4] {
        [Width::OneThird, Width::Half, Width::TwoThirds, Width::Full]
            .map(|width| width.resolve(view))
    }

    #[test]
    fn presets_resolve_against_the_view() {
        assert_eq!(resolve_all(80), [26, 39, 53, 80]);
        assert_eq!(resolve_all(81), [26, 40, 53, 81]);
        assert_eq!(resolve_all(1), [1, 1, 1, 1]);
        assert_eq!(resolve_all(u16::MAX), [21844, 32767, 43689, u16::MAX]);
    }

    #[test]
    fn complementary_presets_fit_with_their_separator() {
        for view in 5..=u16::MAX {
            let [third, half, two_thirds, _] = resolve_all(view).map(u32::from);
            assert!(third + 1 + two_thirds <= u32::from(view), "view {view}");
            assert!(half + 1 + half <= u32::from(view), "view {view}");
        }
    }

    #[test]
    fn cells_are_clamped_to_the_view() {
        for view in [80, 81, 1, u16::MAX] {
            assert_eq!(Width::Cells(0).resolve(view), 1);
            assert_eq!(Width::Cells(u16::MAX).resolve(view), view);
        }
        assert_eq!(Width::Cells(20).resolve(80), 20);
        assert_eq!(Width::Full.resolve(0), 1);
    }
}
