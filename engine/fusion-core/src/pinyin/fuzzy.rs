use crate::FuzzyPair;

use super::data::{self, Syllable};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Component {
    Initial,
    Final,
    Whole,
}

use Component::{Final, Initial, Whole};
use FuzzyPair::*;

const RULES: [(FuzzyPair, Component, &str, &str); 19] = [
    (ZZh, Initial, "z", "zh"),
    (CCh, Initial, "c", "ch"),
    (SSh, Initial, "s", "sh"),
    (NL, Initial, "n", "l"),
    (HF, Initial, "h", "f"),
    (RL, Initial, "r", "l"),
    (AnAng, Final, "an", "ang"),
    (EnEng, Final, "en", "eng"),
    (InIng, Final, "in", "ing"),
    (IanIang, Final, "ian", "iang"),
    (UanUang, Final, "uan", "uang"),
    (FaHua, Whole, "fa", "hua"),
    (FanHuan, Whole, "fan", "huan"),
    (FangHuang, Whole, "fang", "huang"),
    (FeiHui, Whole, "fei", "hui"),
    (FenHun, Whole, "fen", "hun"),
    (FengHong, Whole, "feng", "hong"),
    (FoHuo, Whole, "fo", "huo"),
    (FuHu, Whole, "fu", "hu"),
];

impl FuzzyPair {
    /// Looks up a configuration name such as `z-zh` or `an-ang`.
    pub fn from_name(name: &str) -> Option<Self> {
        let (first, second) = name.split_once('-')?;
        RULES
            .iter()
            .find_map(|&(pair, _, left, right)| (first == left && second == right).then_some(pair))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        RULES.iter().map(|&(pair, ..)| pair)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FuzzyGroups(u32);

impl FuzzyGroups {
    pub(crate) const NONE: Self = Self(0);

    fn single(pair: FuzzyPair) -> Self {
        Self(1 << pair as u32)
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub(crate) fn annotation(self) -> Option<String> {
        if self == Self::NONE {
            return None;
        }
        let mut label = String::from("模糊音 ");
        let mut separator = "";
        for (pair, _, left, right) in RULES {
            if self.0 & Self::single(pair).0 != 0 {
                label.push_str(separator);
                label.push_str(left);
                label.push('/');
                label.push_str(right);
                separator = "、";
            }
        }
        Some(label)
    }
}

fn alternatives<'a>(
    enabled: &'a [FuzzyPair],
    component: Component,
    text: &'static str,
) -> impl Iterator<Item = (&'static str, FuzzyGroups)> + 'a {
    RULES.iter().filter_map(move |&(pair, kind, left, right)| {
        if kind != component || !enabled.contains(&pair) {
            return None;
        }
        if text == left {
            Some((right, FuzzyGroups::single(pair)))
        } else if text == right {
            Some((left, FuzzyGroups::single(pair)))
        } else {
            None
        }
    })
}

pub(super) fn expand(
    syllable: &Syllable,
    enabled: &[FuzzyPair],
    mut add: impl FnMut(&'static str, FuzzyGroups),
) {
    if enabled.is_empty() {
        return;
    }
    let syllables = data::syllables();
    for (text, groups) in alternatives(enabled, Whole, syllable.text) {
        if let Some(reading) = syllables.find(text) {
            add(reading.text, groups);
        }
    }

    let initials = std::iter::once((syllable.initial, FuzzyGroups::NONE)).chain(alternatives(
        enabled,
        Initial,
        syllable.initial,
    ));
    for (initial, initial_group) in initials {
        let finals = std::iter::once((syllable.final_, FuzzyGroups::NONE)).chain(alternatives(
            enabled,
            Final,
            syllable.final_,
        ));
        for (final_, final_group) in finals {
            if initial == syllable.initial && final_ == syllable.final_ {
                continue;
            }
            let mut spelling = String::with_capacity(initial.len() + final_.len());
            spelling.push_str(initial);
            spelling.push_str(final_);
            if let Some(reading) = syllables.find(&spelling) {
                add(reading.text, initial_group.union(final_group));
            }
        }
    }
}

/// An initial substitution can make an otherwise illegal spelling valid (fuan -> huan).
pub(super) fn expand_nonstandard_initial(
    text: &str,
    enabled: &[FuzzyPair],
    mut add: impl FnMut(&'static str, FuzzyGroups),
) {
    if enabled.is_empty() {
        return;
    }
    for (pair, component, left, right) in RULES {
        if component != Initial || !enabled.contains(&pair) {
            continue;
        }
        for (from, to) in [(left, right), (right, left)] {
            if let Some(tail) = text.strip_prefix(from).filter(|tail| !tail.is_empty()) {
                let spelling = format!("{to}{tail}");
                if let Some(reading) = data::syllables()
                    .find(&spelling)
                    .filter(|reading| reading.initial == to)
                {
                    add(reading.text, FuzzyGroups::single(pair));
                }
            }
        }
    }
}
