use std::time::{Duration, Instant};

use crate::settings::ShiftToggle;

const SHIFT_TAP_LIMIT: Duration = Duration::from_millis(500);
const LEFT_SHIFT_KEY: u8 = 0xa0;
const RIGHT_SHIFT_KEY: u8 = 0xa1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftSide {
    Left,
    Right,
}

pub fn other_key_held(keyboard: &[u8; 256], side: Option<ShiftSide>) -> Option<u8> {
    // Win32 virtual keys: Ctrl, Alt, Win, mouse buttons, and the other Shift.
    // IME and printable virtual keys can outlive their real key-down messages.
    const MODIFIERS_AND_BUTTONS: [u8; 13] = [
        0x11, 0xa2, 0xa3, 0x12, 0xa4, 0xa5, 0x5b, 0x5c, 0x01, 0x02, 0x04, 0x05, 0x06,
    ];
    MODIFIERS_AND_BUTTONS
        .into_iter()
        .chain([LEFT_SHIFT_KEY, RIGHT_SHIFT_KEY])
        .find(|&key| {
            keyboard[usize::from(key)] & 0x80 != 0
                && !matches!(
                    (key, side),
                    (LEFT_SHIFT_KEY, Some(ShiftSide::Left))
                        | (RIGHT_SHIFT_KEY, Some(ShiftSide::Right))
                )
        })
}

#[derive(Clone, Copy)]
pub struct InputTime {
    pub at: Instant,
    pub mouse: u64,
}

impl InputTime {
    pub fn follows(self, previous: Self, limit: Duration) -> bool {
        self.mouse == previous.mouse && self.at.saturating_duration_since(previous.at) <= limit
    }
}

#[derive(Clone, Copy)]
pub struct Stroke {
    pub physical_key: u32,
    pub time: InputTime,
    pub repeat: bool,
}

impl Stroke {
    pub fn continues(self, previous: Self, limit: Duration) -> bool {
        !self.repeat
            && self.physical_key == previous.physical_key
            && self.time.follows(previous.time, limit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftRejection {
    OtherHeld(u8),
    OtherKeyDown,
    DifferentShift,
    UnknownSide,
    DisabledSide,
    Timeout,
    Mouse,
    MissingDown,
}

#[derive(Default)]
pub enum ShiftTap {
    #[default]
    Idle,
    Pressed {
        side: Option<ShiftSide>,
        start: InputTime,
    },
    Rejected,
    Released,
}

impl ShiftToggle {
    fn check_side(self, side: Option<ShiftSide>) -> Result<(), ShiftRejection> {
        match (self, side) {
            (Self::Both, _)
            | (Self::Left, Some(ShiftSide::Left))
            | (Self::Right, Some(ShiftSide::Right)) => Ok(()),
            (_, None) => Err(ShiftRejection::UnknownSide),
            _ => Err(ShiftRejection::DisabledSide),
        }
    }
}

fn different_shifts(first: Option<ShiftSide>, second: Option<ShiftSide>) -> bool {
    matches!((first, second), (Some(first), Some(second)) if first != second)
}

impl ShiftTap {
    pub fn down(
        &mut self,
        side: Option<ShiftSide>,
        repeat: bool,
        other_held: Option<u8>,
        when: InputTime,
        setting: ShiftToggle,
    ) -> Result<(), ShiftRejection> {
        if matches!(self, Self::Rejected) || setting == ShiftToggle::Off {
            return Ok(());
        }
        let result = match (&*self, other_held) {
            (_, Some(key)) => Err(ShiftRejection::OtherHeld(key)),
            (Self::Pressed { side: held, .. }, None) if different_shifts(*held, side) => {
                Err(ShiftRejection::DifferentShift)
            }
            (Self::Pressed { .. }, None) => Ok(()),
            (_, None) if repeat => Ok(()),
            _ => setting.check_side(side).map(|()| {
                *self = Self::Pressed { side, start: when };
            }),
        };
        if result.is_err() {
            *self = Self::Rejected;
        }
        result
    }

    pub fn other_key_down(&mut self) -> Result<(), ShiftRejection> {
        if matches!(self, Self::Pressed { .. }) {
            *self = Self::Rejected;
            return Err(ShiftRejection::OtherKeyDown);
        }
        Ok(())
    }

    pub fn up(
        &mut self,
        side: Option<ShiftSide>,
        other_held: Option<u8>,
        when: InputTime,
        setting: ShiftToggle,
        test: bool,
    ) -> Result<bool, ShiftRejection> {
        let result = match *self {
            _ if setting == ShiftToggle::Off => Ok(false),
            Self::Rejected | Self::Released => Ok(false),
            Self::Idle => Err(ShiftRejection::MissingDown),
            Self::Pressed {
                side: pressed,
                start,
            } => setting
                .check_side(pressed)
                .and_then(|()| setting.check_side(side))
                .and_then(|()| {
                    if different_shifts(pressed, side) {
                        Err(ShiftRejection::DifferentShift)
                    } else if let Some(key) = other_held {
                        Err(ShiftRejection::OtherHeld(key))
                    } else if when.mouse != start.mouse {
                        Err(ShiftRejection::Mouse)
                    } else if when.at.saturating_duration_since(start.at) > SHIFT_TAP_LIMIT {
                        Err(ShiftRejection::Timeout)
                    } else {
                        Ok(true)
                    }
                }),
        };
        // Once released, only a fresh key-down can arm the gesture again.
        if !test || result != Ok(true) {
            *self = Self::Released;
        }
        result
    }

    pub fn cancel(&mut self) {
        if !matches!(self, Self::Released) {
            *self = Self::Idle;
        }
    }
}

pub fn caps_passes_through(caps_lock: bool, letter: bool) -> bool {
    caps_lock && letter
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Edit, KeySettings, tests::Scratch};
    use crate::state::{Change, Key, State};
    use fusion_cli::DictionaryPack;
    use fusion_core::{Engine, Settings};

    fn time(at: Instant, millis: u64, mouse: u64) -> InputTime {
        InputTime {
            at: at + Duration::from_millis(millis),
            mouse,
        }
    }

    #[test]
    fn single_shift_commits_raw_text_and_shared_mode_switches_both_ways() {
        let scratch = Scratch::new();
        let mut store = scratch.store();
        let mut other_app = scratch.store();
        assert_eq!(store.current().0.keys, KeySettings::default());
        let mut engine = Engine::new(Settings::default());
        let mut state = State::default();
        for c in "LiKe".chars() {
            state.apply(Key::Character(c), &mut engine, "");
        }
        let start = Instant::now();
        for (side, english) in [(ShiftSide::Left, true), (ShiftSide::Right, false)] {
            let mut tap = ShiftTap::default();
            let setting = store.current().0.keys.shift_toggle;
            tap.down(Some(side), false, None, time(start, 0, 0), setting)
                .unwrap();
            assert_eq!(
                tap.up(Some(side), None, time(start, 80, 0), setting, true),
                Ok(true)
            );
            assert_eq!(
                tap.up(Some(side), None, time(start, 80, 0), setting, false),
                Ok(true)
            );
            assert_eq!(
                tap.up(Some(side), None, time(start, 80, 0), setting, false),
                Ok(false)
            );
            store.save(Edit::ToggleEnglishMode).unwrap();
            other_app.refresh().unwrap();
            let keys = other_app.current().0.keys;
            assert_eq!(keys.english_mode, english);
            let change = state.apply(Key::EnglishMode(keys.english_mode), &mut engine, "");
            if english {
                assert!(matches!(change, Change::Commit { text, .. } if text == "LiKe"));
            }
            assert_eq!(state.english_mode(), english);
            assert_eq!(state.handles(Key::Character('a')), !english);
            assert_eq!(state.handles(Key::Character(',')), !english);
            assert!(caps_passes_through(true, true));
            assert!(!caps_passes_through(true, false));
            assert!(!caps_passes_through(false, true));
            assert!(state.preedit.is_empty() && state.candidates().is_empty());
        }
    }

    #[test]
    fn shift_angle_bracket_chords_turn_pages_without_toggling_english() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        for c in "xian".chars() {
            state.apply(Key::Character(c), &mut engine, "");
        }
        let at = Instant::now();
        for (side, key, page) in [(ShiftSide::Left, '>', 1), (ShiftSide::Right, '<', 0)] {
            let mut tap = ShiftTap::default();
            assert_eq!(
                tap.down(Some(side), false, None, time(at, 0, 0), ShiftToggle::Both),
                Ok(())
            );
            // A test release at this point would toggle, and it keeps the press armed.
            assert_eq!(
                tap.up(Some(side), None, time(at, 10, 0), ShiftToggle::Both, true),
                Ok(true)
            );
            // The comma or period key that produces < or > cancels the tap.
            assert_eq!(tap.other_key_down(), Err(ShiftRejection::OtherKeyDown));
            assert!(matches!(
                state.apply(Key::Character(key), &mut engine, ""),
                Change::Candidates
            ));
            assert_eq!(
                tap.up(Some(side), None, time(at, 30, 0), ShiftToggle::Both, false),
                Ok(false)
            );
            assert!(!state.english_mode());
            assert_eq!(state.page().index, page);
            assert_eq!(state.preedit, "xian");
        }
    }

    #[test]
    fn shift_chords_long_holds_mouse_and_disabled_sides_do_not_toggle() {
        let at = Instant::now();
        let start = time(at, 0, 0);
        for (setting, side, expected) in [
            (ShiftToggle::Both, ShiftSide::Left, true),
            (ShiftToggle::Both, ShiftSide::Right, true),
            (ShiftToggle::Left, ShiftSide::Left, true),
            (ShiftToggle::Left, ShiftSide::Right, false),
            (ShiftToggle::Right, ShiftSide::Left, false),
            (ShiftToggle::Right, ShiftSide::Right, true),
            (ShiftToggle::Off, ShiftSide::Left, false),
            (ShiftToggle::Off, ShiftSide::Right, false),
        ] {
            let mut tap = ShiftTap::default();
            let side = Some(side);
            let down = tap.down(side, false, None, start, setting);
            assert_eq!(down.is_ok(), expected || setting == ShiftToggle::Off);
            assert_eq!(
                tap.up(side, None, time(at, 500, 0), setting, false),
                Ok(expected)
            );
        }

        let mut tap = ShiftTap::default();
        let side = Some(ShiftSide::Left);
        let setting = ShiftToggle::Both;
        tap.down(side, false, None, start, setting).unwrap();
        tap.down(side, true, None, time(at, 490, 0), setting)
            .unwrap();
        assert_eq!(
            tap.up(side, None, time(at, 501, 0), setting, true),
            Err(ShiftRejection::Timeout)
        );
        assert_eq!(
            tap.up(side, None, time(at, 501, 0), setting, false),
            Ok(false)
        );

        tap.down(side, false, None, start, setting).unwrap();
        assert_eq!(
            tap.up(side, None, time(at, 50, 1), setting, false),
            Err(ShiftRejection::Mouse)
        );

        tap.down(side, false, None, start, setting).unwrap();
        assert_eq!(
            tap.down(Some(ShiftSide::Right), false, None, start, setting),
            Err(ShiftRejection::DifferentShift)
        );
        assert_eq!(
            tap.up(side, None, time(at, 50, 0), setting, false),
            Ok(false)
        );
    }

    #[test]
    fn held_keys_ignore_ime_and_printable_codes_but_block_modifiers_and_mouse_buttons() {
        let mut keyboard = [0; 256];
        for key in [0x10, 0xe5, 0xe7, 0xba, b'A', b'1', LEFT_SHIFT_KEY] {
            keyboard[usize::from(key)] = 0x80;
        }
        assert_eq!(other_key_held(&keyboard, Some(ShiftSide::Left)), None);
        assert_eq!(
            other_key_held(&keyboard, Some(ShiftSide::Right)),
            Some(LEFT_SHIFT_KEY)
        );
        assert_eq!(other_key_held(&keyboard, None), Some(LEFT_SHIFT_KEY));
        for key in [
            0x11u8,
            0xa2,
            0xa3,
            0x12,
            0xa4,
            0xa5,
            0x5b,
            0x5c,
            1,
            2,
            4,
            5,
            6,
            RIGHT_SHIFT_KEY,
        ] {
            keyboard[usize::from(key)] = 0x81;
            assert_eq!(other_key_held(&keyboard, Some(ShiftSide::Left)), Some(key));
            keyboard[usize::from(key)] = 1;
            assert_eq!(other_key_held(&keyboard, Some(ShiftSide::Left)), None);
        }
    }

    #[test]
    fn actual_callbacks_can_switch_without_tests_and_consume_the_press_once() {
        let at = Instant::now();
        let side = Some(ShiftSide::Right);
        let setting = ShiftToggle::Both;
        let mut tap = ShiftTap::default();
        assert_eq!(
            tap.up(side, None, time(at, 20, 0), setting, false),
            Err(ShiftRejection::MissingDown)
        );
        tap.down(side, false, None, time(at, 30, 0), setting)
            .unwrap();
        assert_eq!(
            tap.up(side, None, time(at, 80, 0), setting, false),
            Ok(true)
        );
        assert_eq!(
            tap.up(side, None, time(at, 80, 0), setting, false),
            Ok(false)
        );

        tap.down(side, false, None, time(at, 100, 0), setting)
            .unwrap();
        tap.down(side, false, None, time(at, 101, 0), setting)
            .unwrap();
        assert_eq!(
            tap.up(side, None, time(at, 600, 0), setting, true),
            Ok(true)
        );
        assert_eq!(
            tap.up(side, None, time(at, 600, 0), setting, false),
            Ok(true)
        );
        assert_eq!(
            tap.up(side, None, time(at, 600, 0), setting, false),
            Ok(false)
        );

        tap.down(side, false, None, time(at, 700, 0), setting)
            .unwrap();
        tap.down(side, false, None, time(at, 701, 0), setting)
            .unwrap();
        assert_eq!(
            tap.up(side, None, time(at, 1201, 0), setting, true),
            Err(ShiftRejection::Timeout)
        );
    }

    #[test]
    fn blocked_or_canceled_shift_cannot_be_rearmed_by_a_duplicate_down() {
        let at = Instant::now();
        let start = time(at, 0, 0);
        let end = time(at, 80, 0);
        let side = Some(ShiftSide::Left);
        let setting = ShiftToggle::Both;
        let mut tap = ShiftTap::default();
        assert_eq!(
            tap.down(side, false, Some(0xa2), start, setting),
            Err(ShiftRejection::OtherHeld(0xa2))
        );
        tap.down(side, false, None, start, setting).unwrap();
        assert_eq!(tap.up(side, None, end, setting, false), Ok(false));

        tap.down(side, false, None, start, setting).unwrap();
        assert_eq!(tap.other_key_down(), Err(ShiftRejection::OtherKeyDown));
        tap.other_key_down().unwrap();
        tap.down(side, false, None, start, setting).unwrap();
        assert_eq!(tap.up(side, None, end, setting, false), Ok(false));

        tap.down(side, false, None, start, setting).unwrap();
        assert_eq!(
            tap.up(side, Some(0x5b), end, setting, false),
            Err(ShiftRejection::OtherHeld(0x5b))
        );

        tap.down(side, false, None, start, setting).unwrap();
        tap.cancel();
        assert_eq!(
            tap.up(side, None, end, setting, false),
            Err(ShiftRejection::MissingDown)
        );
    }

    #[test]
    fn unknown_shift_side_can_only_switch_in_both_mode() {
        let at = Instant::now();
        let start = time(at, 0, 0);
        let end = time(at, 80, 0);
        for (setting, down, up) in [
            (ShiftToggle::Both, Ok(()), Ok(true)),
            (
                ShiftToggle::Left,
                Err(ShiftRejection::UnknownSide),
                Ok(false),
            ),
            (
                ShiftToggle::Right,
                Err(ShiftRejection::UnknownSide),
                Ok(false),
            ),
            (ShiftToggle::Off, Ok(()), Ok(false)),
        ] {
            let mut tap = ShiftTap::default();
            assert_eq!(tap.down(None, false, None, start, setting), down);
            assert_eq!(tap.up(None, None, end, setting, false), up);
        }

        let mut tap = ShiftTap::default();
        let side = Some(ShiftSide::Left);
        tap.down(None, false, None, start, ShiftToggle::Both)
            .unwrap();
        assert_eq!(tap.up(side, None, end, ShiftToggle::Both, false), Ok(true));
        tap.down(side, false, None, start, ShiftToggle::Left)
            .unwrap();
        assert_eq!(
            tap.up(None, None, end, ShiftToggle::Left, false),
            Err(ShiftRejection::UnknownSide)
        );
    }
}
