use windows::Win32::Foundation::RECT;

pub(super) fn composition_has_note_row(japanese: bool, shape_codes: bool) -> bool {
    japanese || shape_codes
}

pub(super) fn stable_width(needed: i32, previous: i32, limit: i32) -> i32 {
    // Keep small decreases. Grow immediately or shrink below 75% of the previous width.
    let width = if i64::from(needed) * 4 < i64::from(previous) * 3 {
        needed
    } else {
        needed.max(previous)
    };
    width.min(limit)
}

#[derive(Default)]
pub(super) struct CandidateRows {
    pub show_notes: bool,
    main_top: i32,
    main_height: i32,
    note_top: i32,
    note_height: i32,
    height: i32,
}

impl CandidateRows {
    pub fn new(main_line: i32, note_line: i32, gap: i32, padding: i32, show_notes: bool) -> Self {
        Self {
            show_notes,
            main_top: padding / 2,
            main_height: main_line,
            note_top: main_line + padding / 2 + gap,
            note_height: note_line,
            height: main_line + padding + if show_notes { gap + note_line } else { 0 },
        }
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn areas(&self, cell: RECT) -> (RECT, RECT) {
        let main_top = cell.top + self.main_top;
        let note_top = cell.top + self.note_top;
        (
            RECT {
                top: main_top,
                bottom: main_top + self.main_height,
                ..cell
            },
            RECT {
                top: note_top,
                bottom: note_top + self.note_height,
                ..cell
            },
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub anchor: RECT,
    work: RECT,
    pub rect: RECT,
    above: bool,
    shifted_left: bool,
}

impl Placement {
    pub fn in_work(self, work: RECT) -> bool {
        self.work == work
    }

    pub fn max_width(previous: Option<Self>, work: RECT) -> i32 {
        match previous.filter(|last| last.work == work && last.shifted_left) {
            Some(last) => work.right - last.rect.left,
            None => work.right - work.left,
        }
    }

    pub fn place(
        previous: Option<Self>,
        anchor: RECT,
        work: RECT,
        width: i32,
        height: i32,
        gap: i32,
        growth_room: i32,
    ) -> Option<Self> {
        let previous = previous.filter(|last| last.work == work);
        let anchor = previous.map_or(anchor, |last| last.anchor);
        let left = previous.map_or(anchor.left.max(work.left), |last| last.rect.left);
        let overflow = left > work.right - width;
        let left = if overflow {
            // Leave some space for future growth. Once shifted, layout fits the remaining space.
            (work.right - width - growth_room).max(work.left)
        } else {
            left
        };
        let below = anchor.bottom.saturating_add(gap).max(work.top);
        let above = previous.is_some_and(|last| last.above) || below > work.bottom - height;
        let top = if above {
            anchor.top.saturating_sub(gap).min(work.bottom) - height
        } else {
            below
        };
        if top < work.top {
            return None;
        }
        Some(Self {
            anchor,
            work,
            rect: RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
            above,
            shifted_left: overflow || previous.is_some_and(|last| last.shifted_left),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{CandidateRows, RECT, composition_has_note_row, stable_width};

    #[test]
    fn composition_rows_follow_settings_and_keep_vertical_padding() {
        for (japanese, shape_codes, height) in [
            (false, false, 32),
            (false, true, 50),
            (true, false, 50),
            (true, true, 50),
        ] {
            let show_notes = composition_has_note_row(japanese, shape_codes);
            let rows = CandidateRows::new(24, 16, 2, 8, show_notes);
            assert_eq!(rows.height(), height);
            let cell = RECT {
                left: 10,
                top: 40,
                right: 100,
                bottom: 40 + height,
            };
            let (main, note) = rows.areas(cell);
            assert_eq!((main.top, main.bottom), (44, 68));
            assert_eq!(main.top - cell.top, 4);
            if show_notes {
                assert_eq!((note.top, note.bottom), (70, 86));
                assert_eq!(cell.bottom - note.bottom, 4);
            } else {
                assert_eq!(cell.bottom - main.bottom, 4);
            }
        }
    }

    #[test]
    fn width_grows_and_shrinks_within_the_work_area() {
        assert_eq!(stable_width(1200, 771, 1300), 1200);
        assert_eq!(stable_width(771, 1200, 1300), 771);
        assert_eq!(stable_width(1400, 771, 1300), 1300);
        assert_eq!(stable_width(900, 1000, 800), 800);
        assert_eq!(stable_width(771, 0, 1300), 771);
    }

    #[test]
    fn typing_sequences_keep_chinese_width_stable_and_shrink_after_long_candidates() {
        // Include the original inline-note `ujuz` widths to exercise a large drop.
        for (keys, needed, expected) in [
            (
                "nihaoshijie",
                &[771, 771, 771, 771, 771, 771, 771, 879, 771, 1005, 1005][..],
                &[771, 771, 771, 771, 771, 771, 771, 879, 879, 1005, 1005][..],
            ),
            (
                "nihkuiji",
                &[771, 771, 771, 771, 771, 897, 771, 1041],
                &[771, 771, 771, 771, 771, 897, 897, 1041],
            ),
            ("ujuz", &[771, 771, 1212, 771], &[771, 771, 1212, 771]),
            ("ujuz", &[771, 771, 933, 771], &[771, 771, 933, 933]),
        ] {
            let mut previous = 0;
            for (index, (&needed, &expected)) in needed.iter().zip(expected).enumerate() {
                previous = stable_width(needed, previous, 1300);
                assert_eq!(previous, expected, "{}", &keys[..=index]);
            }
        }
    }

    #[test]
    fn small_fluctuations_at_the_shrink_threshold_settle() {
        let mut previous = 1000;
        for (needed, expected) in [
            (751, 1000),
            (750, 1000),
            (751, 1000),
            (749, 749),
            (751, 751),
            (749, 751),
            (750, 751),
        ] {
            let width = stable_width(needed, previous, 1300);
            assert_eq!(width, expected);
            previous = width;
        }
    }
}
