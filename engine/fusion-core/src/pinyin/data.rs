use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Syllable {
    #[serde(rename = "syllable")]
    pub text: &'static str,
    pub initial: &'static str,
    #[serde(rename = "final")]
    pub final_: &'static str,
    rare: bool,
    #[serde(skip)]
    id: SyllableId,
}

/// A zero-based index into the shared pinyin syllable inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SyllableId(u16);

impl SyllableId {
    pub fn from_spelling(spelling: &str) -> Option<Self> {
        syllables().find(spelling).map(|entry| entry.id)
    }

    pub fn from_raw(raw: u16) -> Option<Self> {
        syllables().by_id.get(usize::from(raw)).map(|_| Self(raw))
    }

    pub fn raw(self) -> u16 {
        self.0
    }

    pub fn spelling(self) -> &'static str {
        self.entry().text
    }

    pub fn initial(self) -> &'static str {
        self.entry().initial
    }

    fn entry(self) -> &'static Syllable {
        let table = syllables();
        &table.all[table.by_id[usize::from(self.0)]]
    }
}

pub(crate) fn matching_syllables(prefix: &str) -> impl Iterator<Item = SyllableId> + use<> {
    let table = syllables();
    table
        .find(prefix)
        .into_iter()
        .chain(table.completions(prefix))
        .map(|entry| entry.id)
}

pub(super) struct Syllables {
    all: Vec<Syllable>,
    by_id: Vec<usize>,
    by_text: HashMap<&'static str, usize>,
    prefixes: HashMap<&'static str, Vec<usize>>,
    pub initials: HashSet<&'static str>,
    pub max_len: usize,
}

impl Syllables {
    pub fn find(&self, text: &str) -> Option<&Syllable> {
        self.by_text.get(text).map(|&index| &self.all[index])
    }

    pub fn completions<'a>(&'a self, prefix: &str) -> impl Iterator<Item = &'a Syllable> + use<'a> {
        self.prefixes
            .get(prefix)
            .into_iter()
            .flatten()
            .map(|&index| &self.all[index])
    }

    fn read() -> Self {
        let mut all: Vec<Syllable> =
            serde_json::from_str(include_str!("../../../../data/pinyin_syllables.json"))
                .expect("valid embedded pinyin syllables");
        for (index, syllable) in all.iter_mut().enumerate() {
            syllable.id = SyllableId(u16::try_from(index).expect("syllable ID fits in u16"));
        }
        // Preserve inventory order within the common and rare groups.
        all.sort_by_key(|syllable| syllable.rare);
        let mut by_id = vec![0; all.len()];
        let mut by_text = HashMap::new();
        let mut prefixes = HashMap::<_, Vec<_>>::new();
        let mut initials = HashSet::new();
        let mut max_len = 0;
        for (index, syllable) in all.iter().enumerate() {
            by_id[usize::from(syllable.id.raw())] = index;
            by_text.insert(syllable.text, index);
            if !syllable.initial.is_empty() {
                initials.insert(syllable.initial);
            }
            max_len = max_len.max(syllable.text.len());
            for end in 1..syllable.text.len() {
                prefixes
                    .entry(&syllable.text[..end])
                    .or_default()
                    .push(index);
            }
        }
        Self {
            all,
            by_id,
            by_text,
            prefixes,
            initials,
            max_len,
        }
    }
}

pub(super) fn syllables() -> &'static Syllables {
    static SYLLABLES: OnceLock<Syllables> = OnceLock::new();
    SYLLABLES.get_or_init(Syllables::read)
}

type KeyMap = HashMap<&'static str, Vec<&'static str>>;

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'static"))]
struct SchemeList {
    schemes: Vec<Scheme>,
}

#[derive(Deserialize)]
pub(super) struct Scheme {
    pub id: &'static str,
    initials: KeyMap,
    finals: KeyMap,
    zero_initial: Option<KeyMap>,
    overrides: KeyMap,
    jqxy_u_alt_v: bool,
    #[serde(skip)]
    index: OnceLock<ShuangpinIndex>,
}

impl Scheme {
    fn add_code(&self, syllable: &'static Syllable, mut add: impl FnMut([u8; 2])) {
        if let Some(codes) = self.overrides.get(syllable.text) {
            for code in codes {
                add(code.as_bytes().try_into().expect("two-key override"));
            }
            return;
        }
        if syllable.initial.is_empty() {
            for code in self
                .zero_initial
                .iter()
                .filter_map(|map| map.get(syllable.text))
                .flatten()
            {
                add(code
                    .as_bytes()
                    .try_into()
                    .expect("two-key zero-initial code"));
            }
            return;
        }

        let initials = self
            .initials
            .get(syllable.initial)
            .map_or_else(|| std::slice::from_ref(&syllable.initial), Vec::as_slice);
        let alt_v = self.jqxy_u_alt_v
            && matches!(syllable.initial, "j" | "q" | "x" | "y")
            && syllable.final_ == "u";
        for initial in initials {
            let finals = self.finals.get(syllable.final_).into_iter().flatten();
            let alternate = self.finals.get("v").filter(|_| alt_v).into_iter().flatten();
            for final_key in finals.chain(alternate) {
                add([initial.as_bytes()[0], final_key.as_bytes()[0]]);
            }
        }
    }

    pub fn index(&self) -> &ShuangpinIndex {
        self.index.get_or_init(|| {
            let mut index = ShuangpinIndex::default();
            for map in [&self.initials, &self.finals, &self.overrides]
                .into_iter()
                .chain(self.zero_initial.iter())
            {
                index
                    .occupied
                    .extend(map.values().flatten().flat_map(|keys| keys.bytes()));
            }
            for syllable in &syllables().all {
                self.add_code(syllable, |code| {
                    index.occupied.extend(code);
                    let readings = index.exact.entry(code).or_default();
                    if readings
                        .last()
                        .is_none_or(|previous| previous.text != syllable.text)
                    {
                        readings.push(syllable);
                    }
                    let completions = index.prefixes.entry(code[0]).or_default();
                    if completions
                        .last()
                        .is_none_or(|previous| previous.text != syllable.text)
                    {
                        completions.push(syllable);
                    }
                });
            }
            index
        })
    }
}

#[derive(Default)]
pub(super) struct ShuangpinIndex {
    pub exact: HashMap<[u8; 2], Vec<&'static Syllable>>,
    pub prefixes: HashMap<u8, Vec<&'static Syllable>>,
    pub occupied: HashSet<u8>,
}

pub(crate) fn xiaohe_readings(code: [u8; 2]) -> impl Iterator<Item = SyllableId> {
    schemes()
        .iter()
        .find(|scheme| scheme.id == "xiaohe")
        .expect("embedded Xiaohe scheme")
        .index()
        .exact
        .get(&code)
        .into_iter()
        .flatten()
        .map(|syllable| syllable.id)
}

pub(super) fn schemes() -> &'static [Scheme] {
    static SCHEMES: OnceLock<SchemeList> = OnceLock::new();
    &SCHEMES
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../../../data/shuangpin_schemes.json"))
                .expect("valid embedded shuangpin schemes")
        })
        .schemes
}
