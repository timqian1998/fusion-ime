pub(super) mod auxiliary;
mod compound;

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
};

use crate::{
    Candidate, CandidateSource, Language, Settings,
    dictionary::{Dictionary, DictionarySet, JaCandidateWord, JaWord, Kind, Loanword},
    pinyin::Lattice,
    ranking::{JapaneseEvidence, JapaneseRankingConfig, is_han, is_kana},
    romaji::{Reading, hiragana_to_katakana, katakana_to_hiragana, loose_key},
};

use super::{Budget, candidate, mixed};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    Exact,
    Mixed,
    Loanword,
    LoanwordByOriginal,
    Loose,
    Auxiliary,
    Prefix,
    PinyinOnly,
}

// Larger groups and costs rank later. Convert corpus counts to a logarithmic
// scale so a match penalty can compensate for a modest frequency difference.
type Rank = (bool, i64, Match, usize, i32);

fn rank(config: &JapaneseRankingConfig, kind: Match, parser: usize, cost: i32) -> Rank {
    let rank_cost = if cost < 0 {
        (-1024.0 * (-f64::from(cost) / 1024.0).ln_1p()).round() as i64
    } else {
        i64::from(cost) / 32
    };
    let penalty = match kind {
        Match::Exact => 0,
        // Prefer a full dictionary word when the corpus scores are close.
        // 256 log-cost units are roughly a 28% frequency advantage.
        Match::Auxiliary => 256,
        Match::Mixed | Match::PinyinOnly => config.mixed,
        Match::Loanword | Match::LoanwordByOriginal => config.loanword,
        Match::Loose => config.loose,
        Match::Prefix => config.prefix,
    };
    let parser_cost = i64::from(u32::try_from(parser).unwrap_or(u32::MAX))
        .saturating_mul(i64::from(config.parsing));
    (
        cost >= 0,
        parser_cost.saturating_add(rank_cost + i64::from(penalty)),
        kind,
        parser,
        cost,
    )
}

struct Hit<'a> {
    text: &'a str,
    reading: Option<&'a str>,
    rank: Rank,
    source: CandidateSource,
    annotation: Option<String>,
    aligned: bool,
    proper_name: bool,
}

// All prefixes share the same lane-order flags. Use the remaining fields of
// Hit::order so the same shortlist works for paged and first-page queries.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Prefix<'a> {
    rank: Rank,
    reading_len: usize,
    text: &'a str,
    reading: &'a str,
}

struct OwnedPrefix {
    rank: Rank,
    text: String,
    reading: String,
}

impl From<Prefix<'_>> for OwnedPrefix {
    fn from(prefix: Prefix<'_>) -> Self {
        Self {
            rank: prefix.rank,
            text: prefix.text.into(),
            reading: prefix.reading.into(),
        }
    }
}

impl OwnedPrefix {
    fn view(&self) -> Prefix<'_> {
        Prefix {
            rank: self.rank,
            reading_len: self.reading.len(),
            text: &self.text,
            reading: &self.reading,
        }
    }
}

// Short kana prefixes can match tens of thousands of dictionary rows. Cache the
// bounded shortlist and its alternate readings, independent of candidate ranking
// and learning. Dictionary owners share this across transient host engines.
#[derive(Default)]
pub(crate) struct PrefixMemo(Mutex<VecDeque<MemoEntry>>);

#[derive(Copy, Clone, PartialEq, Eq)]
struct MemoKey {
    key: u8,
    limit: usize,
    prefix_penalty: u32,
    parsing_penalty: u32,
}

struct MemoEntry {
    key: MemoKey,
    wanted: Option<HashSet<String>>,
    prefixes: Arc<Vec<OwnedPrefix>>,
}

impl PrefixMemo {
    fn get(
        &self,
        key: MemoKey,
        wanted: Option<&HashSet<&str>>,
        lookup: impl FnOnce() -> Vec<OwnedPrefix>,
    ) -> Arc<Vec<OwnedPrefix>> {
        {
            let mut entries = self.0.lock().expect("Japanese prefix cache lock");
            if let Some(index) = entries.iter().position(|entry| {
                entry.key == key
                    && match (&entry.wanted, wanted) {
                        (None, None) => true,
                        (Some(saved), Some(wanted)) => {
                            saved.len() == wanted.len()
                                && wanted.iter().all(|text| saved.contains(*text))
                        }
                        _ => false,
                    }
            }) {
                let entry = entries.remove(index).unwrap();
                let prefixes = Arc::clone(&entry.prefixes);
                entries.push_back(entry);
                return prefixes;
            }
        }
        let prefixes = Arc::new(lookup());
        if prefixes.len() <= 64 {
            let mut entries = self.0.lock().expect("Japanese prefix cache lock");
            if entries.len() == 16 {
                entries.pop_front();
            }
            entries.push_back(MemoEntry {
                key,
                wanted: wanted.map(|wanted| wanted.iter().map(|&text| text.to_owned()).collect()),
                prefixes: Arc::clone(&prefixes),
            });
        }
        prefixes
    }
}

impl<'a> Prefix<'a> {
    fn hit(self) -> Hit<'a> {
        Hit {
            text: self.text,
            reading: Some(self.reading),
            rank: self.rank,
            source: CandidateSource::DictionaryPrefix,
            annotation: None,
            aligned: false,
            proper_name: false,
        }
    }
}

pub(super) struct PrefixHits<'a> {
    limit: usize,
    ranked: BTreeSet<Prefix<'a>>,
}

impl<'a> PrefixHits<'a> {
    fn collect(
        lexicon: Dictionary<'a>,
        keys: &str,
        readings: &[Reading],
        config: &JapaneseRankingConfig,
        limit: usize,
    ) -> Self {
        let mut ranked = BTreeSet::new();
        let mut best = HashMap::<&str, Prefix<'_>>::new();
        for (parser_cost, word) in prefix_words(lexicon, keys, readings) {
            let order = prefix_order(config, parser_cost, &word);
            if ranked.len() == limit && ranked.last().is_some_and(|worst| order >= *worst) {
                continue;
            }
            if !dictionary_spelling(word.surface, word.reading, word.rank_cost) {
                continue;
            }
            if limit != usize::MAX {
                if let Some(previous) = best.get(word.surface) {
                    if order >= *previous {
                        continue;
                    }
                    ranked.remove(previous);
                } else if ranked.len() == limit {
                    let worst: Prefix<'_> = ranked.pop_last().expect("a full shortlist");
                    best.remove(worst.text);
                }
                best.insert(word.surface, order);
            }
            ranked.insert(order);
        }
        Self { limit, ranked }
    }
}

fn prefix_words<'a, 'q>(
    lexicon: Dictionary<'a>,
    keys: &'q str,
    readings: &'q [Reading],
) -> impl Iterator<Item = (usize, JaCandidateWord<'a>)> + use<'a, 'q> {
    readings
        .iter()
        .filter(|reading| !reading.hiragana.is_empty())
        .flat_map(move |reading| {
            lexicon
                .ja_candidates(&reading.hiragana, true, false)
                .into_iter()
                .flatten()
                .flatten()
                .filter(move |word| word.reading != reading.hiragana || !consumed(reading, keys))
                .map(move |word| (reading.cost, word))
        })
}

fn prefix_order<'a>(
    config: &JapaneseRankingConfig,
    parser_cost: usize,
    word: &JaCandidateWord<'a>,
) -> Prefix<'a> {
    Prefix {
        rank: rank(config, Match::Prefix, parser_cost, word.rank_cost),
        reading_len: word.reading.len(),
        text: word.surface,
        reading: word.reading,
    }
}

type HitOrder<'a> = (
    bool,
    u8,
    bool,
    bool,
    bool,
    Rank,
    usize,
    &'a str,
    Option<&'a str>,
    bool,
);

struct ComposedHit {
    text: String,
    reading: String,
    rank: Rank,
    source: CandidateSource,
    strict: bool,
    reserve_spelling: bool,
    aligned: bool,
}

impl ComposedHit {
    fn new(
        word: &JaWord<'_>,
        suffix: auxiliary::Suffix,
        parser_cost: usize,
        source: CandidateSource,
        strict: bool,
        bigrams: Option<Dictionary<'_>>,
        config: &JapaneseRankingConfig,
    ) -> Option<Self> {
        let mut rank = rank(
            config,
            Match::Auxiliary,
            parser_cost,
            suffix.rank_cost(word, bigrams)?,
        );
        if source != CandidateSource::Dictionary {
            rank.1 += i64::from(config.mixed);
        }
        Some(Self {
            text: [word.surface, suffix.text].concat(),
            reading: [word.reading, suffix.text].concat(),
            rank,
            source,
            strict,
            reserve_spelling: strict
                && match source {
                    CandidateSource::Dictionary => auxiliary::is_compound_kana_alternate(word),
                    CandidateSource::MixedReading => {
                        word.surface
                            .chars()
                            .filter(|&ch| is_han(ch))
                            .take(2)
                            .count()
                            == 2
                    }
                    _ => false,
                },
            aligned: false,
        })
    }
}

impl<'a> Hit<'a> {
    fn order(
        prefer_pinyin: bool,
        original_first: bool,
        has_composed: bool,
    ) -> impl Fn(&Self) -> HitOrder<'a> {
        move |hit| {
            // With compositions present, compare complete forms on the same cost
            // scale and keep partial matches behind them.
            let tier = if has_composed {
                match hit.rank.2 {
                    Match::Exact | Match::Mixed | Match::Loanword | Match::LoanwordByOriginal => 0,
                    Match::Auxiliary => u8::from(hit.rank.0),
                    Match::Loose | Match::Prefix | Match::PinyinOnly => 2,
                }
            } else {
                0
            };
            (
                hit.source == CandidateSource::RareMixedReading,
                tier,
                original_first && hit.rank.2 == Match::Prefix,
                hit.rank.0,
                (hit.rank.2 == Match::PinyinOnly) != prefer_pinyin,
                hit.rank,
                hit.reading.unwrap_or(hit.text).len(),
                hit.text,
                hit.reading,
                hit.annotation.is_none(),
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn query<'d>(
    keys: &str,
    readings: &[Reading],
    lattice: Option<&Lattice<'_>>,
    dicts: DictionarySet<'d>,
    settings: &Settings,
    budget: Budget,
    full_tail: bool,
    japanese_context: bool,
    chinese: (&[Candidate], bool),
    cache: Option<&mut Option<PrefixHits<'d>>>,
    memo: &PrefixMemo,
) -> (Vec<Candidate>, Vec<Candidate>, JapaneseEvidence) {
    if auxiliary::possible_end(keys) {
        query_impl::<true>(
            keys,
            readings,
            lattice,
            dicts,
            settings,
            budget,
            full_tail,
            japanese_context,
            chinese,
            cache,
            memo,
        )
    } else {
        query_impl::<false>(
            keys,
            readings,
            lattice,
            dicts,
            settings,
            budget,
            full_tail,
            japanese_context,
            chinese,
            cache,
            memo,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn query_impl<'d, const COMPOSE: bool>(
    keys: &str,
    readings: &[Reading],
    lattice: Option<&Lattice<'_>>,
    dicts: DictionarySet<'d>,
    settings: &Settings,
    budget: Budget,
    full_tail: bool,
    japanese_context: bool,
    (chinese_page, weak_chinese): (&[Candidate], bool),
    cache: Option<&mut Option<PrefixHits<'d>>>,
    memo: &PrefixMemo,
) -> (Vec<Candidate>, Vec<Candidate>, JapaneseEvidence) {
    let show_originals = settings.languages.english;
    let Budget { limit, paged } = budget;
    let config = &settings.ranking.japanese_lane;
    let mut evidence = JapaneseEvidence::from_readings(keys, readings);
    let lexicon = dicts.get(Kind::Japanese);
    let bigrams = if COMPOSE {
        dicts.get(Kind::JapaneseBigram)
    } else {
        None
    };
    let cached_prefixes;
    let cached_alternates;
    let mut hits = Vec::new();
    let mut composed = Vec::new();
    let mut originals = Vec::new();
    let mut exact_floor: Option<i64> = None;
    let mut best_exact = None;
    if let Some(lexicon) = lexicon {
        if COMPOSE {
            add_romaji_composed_hits(keys, readings, lexicon, bigrams, config, &mut composed);
        }
        for reading in readings.iter().filter(|reading| consumed(reading, keys)) {
            let Ok(words) = lexicon.ja_candidates(&reading.hiragana, false, true) else {
                continue;
            };
            for word in words.flatten() {
                if !dictionary_spelling(word.surface, word.reading, word.rank_cost) {
                    continue;
                }
                let rank = rank(config, Match::Exact, reading.cost, word.rank_cost);
                let found = (rank, word.surface, !word.proper_name);
                best_exact =
                    Some(best_exact.map_or(found, |best: (Rank, &str, bool)| best.min(found)));
                if !rank.0 {
                    exact_floor = Some(exact_floor.map_or(rank.1, |cost| cost.max(rank.1)));
                }
                hits.push(Hit {
                    text: word.surface,
                    reading: Some(word.reading),
                    rank,
                    source: CandidateSource::Dictionary,
                    annotation: None,
                    aligned: false,
                    proper_name: word.proper_name,
                });
            }
        }
        evidence.exact = best_exact.is_some();
        evidence.romaji_exact = evidence.exact;
        evidence.proper_name = best_exact.is_some_and(|(_, _, ordinary)| !ordinary);
    }
    if let (Some(index), Some(lattice)) = (dicts.get(Kind::JapaneseMixed), lattice) {
        let explicit_small_tsu = ["xtsu", "xtu", "ltsu", "ltu"]
            .iter()
            .any(|suffix| keys.ends_with(suffix));
        mixed::query(
            lattice,
            index,
            COMPOSE && lexicon.is_some(),
            |word, cost, exact_pinyin| {
                let mixed = word.aligned_reading || word.surface.chars().any(is_kana);
                let explicit_mixed = mixed
                    && exact_pinyin
                    && explicit_small_tsu
                    && word.surface.ends_with(['っ', 'ッ']);
                if !mixed && word.rank_cost >= 0 && !japanese_context && !word.rare_reading {
                    return;
                }
                if !word.rare_reading {
                    evidence.exact |= mixed;
                    evidence.mixed |= mixed && cost == 0 || explicit_mixed;
                    evidence.mixed_corpus |=
                        mixed && word.rank_cost <= settings.ranking.japanese_mixed_reserve_cost;
                    evidence.pinyin_only |= !mixed;
                }
                if word.aligned_reading && cost == 0 {
                    evidence.corpus_exact.insert(word.surface.to_owned());
                }
                if weak_chinese
                    && !japanese_context
                    && !mixed
                    && cost == 0
                    && word.rank_cost < 0
                    && !word.rare_reading
                    && let Some(lexicon) = lexicon
                    && let Ok(mut forms) =
                        lexicon.ja_exact(word.reading).map(|forms| forms.flatten())
                    && forms.any(|form| {
                        form.surface == word.surface
                            && form.rank_cost < 0
                            && form.pos.starts_with("名詞,固有名詞,")
                    })
                {
                    evidence.pinyin_names.insert(word.surface.to_owned());
                }
                let (kind, source) = if mixed {
                    (Match::Mixed, CandidateSource::MixedReading)
                } else {
                    (Match::PinyinOnly, CandidateSource::PinyinOnly)
                };
                let mut rank = rank(config, kind, cost, word.rank_cost);
                if explicit_mixed {
                    // An explicitly typed small tsu is a complete kana segment.
                    // Let it compete with the equivalent full romaji lookup.
                    rank.1 -= i64::from(config.mixed);
                }
                hits.push(Hit {
                    text: word.surface,
                    reading: Some(word.reading),
                    rank,
                    source: if word.rare_reading {
                        CandidateSource::RareMixedReading
                    } else {
                        source
                    },
                    annotation: None,
                    aligned: word.aligned_reading,
                    proper_name: false,
                });
            },
            |word, cost, strict, suffix| {
                if let Some(lexicon) = lexicon
                    && let Ok(words) = lexicon.ja_exact(word.reading)
                {
                    let source = if word.rare_reading {
                        CandidateSource::RareMixedReading
                    } else {
                        CandidateSource::MixedReading
                    };
                    composed.extend(
                        words
                            .flatten()
                            .filter(|base| base.surface == word.surface && suffix.accepts(base))
                            .filter_map(|base| {
                                let mut form = ComposedHit::new(
                                    &base, suffix, cost, source, strict, bigrams, config,
                                )?;
                                form.aligned = word.aligned_reading;
                                Some(form)
                            }),
                    );
                }
            },
        );
    }
    if let Some(lexicon) = dicts.get(Kind::Loanwords) {
        let mut by_kana = HashMap::new();
        for reading in readings.iter().filter(|r| consumed(r, keys)) {
            if let Ok(words) = lexicon.loanword_by_kana(&reading.hiragana) {
                for word in words.flatten() {
                    add_loanword(&mut by_kana, word, &reading.hiragana, reading.cost);
                }
            }
        }
        let mut matched: Vec<_> = by_kana.into_values().collect();
        matched.sort_by_cached_key(|(match_rank, word)| {
            (
                *match_rank,
                japanese_cost(dicts, word.katakana, |cost, _| cost).unwrap_or(i16::MAX),
                word.katakana,
            )
        });
        for ((kind, cost, ..), word) in matched.into_iter().take(limit) {
            if show_originals && !word.original.is_empty() {
                let language = if matches!(word.language, "" | "eng" | "eng?") {
                    Language::English
                } else {
                    Language::Other
                };
                let mut original = candidate(
                    word.original,
                    language,
                    &katakana_to_hiragana(word.katakana),
                    CandidateSource::Loanword,
                    0.0,
                    keys.len(),
                );
                original.annotation = annotation(&word);
                originals.push(original);
            }
            // A known loanword alias has always counted as a full word hit in T08.
            evidence.exact = true;
            evidence.romaji_exact = true;
            hits.push(loanword_hit(
                &word,
                kind,
                cost,
                dicts,
                config,
                show_originals,
            ));
        }
        if let Ok(words) = lexicon.loanword_by_original(&keys.to_lowercase()) {
            for word in words.flatten() {
                evidence.exact = true;
                evidence.by_original = true;
                hits.push(loanword_hit(
                    &word,
                    Match::LoanwordByOriginal,
                    0,
                    dicts,
                    config,
                    show_originals,
                ));
            }
        }
    }

    if let Some(lexicon) = lexicon {
        let before = hits.len();
        add_loose_hits(keys, readings, lexicon, config, &mut hits);
        if hits.len() > before {
            evidence.exact = true;
            evidence.romaji_loose = true;
        }
    }
    if let Some(floor) = exact_floor {
        for hit in hits
            .iter_mut()
            .filter(|hit| !hit.rank.0 && hit.rank.2 == Match::Loose)
        {
            hit.rank.1 = hit.rank.1.max(floor.saturating_add(1));
        }
    }
    if COMPOSE && !evidence.romaji_exact && !evidence.mixed && !evidence.by_original {
        // Productive forms count as full readings only with corpus support and
        // a strict parse (terminal n in ません uses the normal romaji preview).
        for form in composed.iter().filter(|form| form.strict && !form.rank.0) {
            match form.source {
                CandidateSource::Dictionary => evidence.romaji_exact = true,
                CandidateSource::MixedReading => {
                    evidence.mixed = true;
                    evidence.mixed_corpus |=
                        form.rank.4 <= settings.ranking.japanese_mixed_reserve_cost;
                }
                _ => {}
            }
        }
        evidence.exact |= evidence.romaji_exact || evidence.mixed;
    }
    if COMPOSE {
        // Complete compound forms can use the first-page reserve even when
        // the stem did not occur in the corpus.
        evidence.corpus_exact.extend(
            composed
                .iter()
                .filter(|form| form.reserve_spelling)
                .map(|form| form.text.clone()),
        );
        hits.extend(composed.iter().map(|form| Hit {
            text: &form.text,
            reading: Some(&form.reading),
            rank: form.rank,
            source: form.source,
            annotation: None,
            aligned: form.aligned,
            proper_name: false,
        }));
    }
    // In Japanese mode, favor full Mandarin matches when there is no
    // full romaji or corpus-supported mixed match in the same frequency tier.
    let prefer_pinyin =
        paged && japanese_context && !evidence.romaji_exact && !evidence.mixed_corpus;
    let has_composed = COMPOSE && !composed.is_empty();
    let order = Hit::order(prefer_pinyin, !paged && evidence.by_original, has_composed);
    let kana = readings.iter().find(|reading| !reading.hiragana.is_empty());
    let katakana = kana.map(|reading| hiragana_to_katakana(&reading.hiragana));
    let fallbacks = kana.zip(katakana.as_deref()).map(|(reading, kata)| {
        let hira = reading.hiragana.as_str();
        if looks_like_loanword(hira) {
            [kata, hira]
        } else {
            [hira, kata]
        }
    });
    for hit in &hits {
        if hit.source != CandidateSource::RareMixedReading
            && !hit.rank.0
            && (hit.rank.2 == Match::Exact
                || hit.rank.2 == Match::Mixed
                    && hit.rank.3 == 0
                    && hit.rank.4 <= settings.ranking.japanese_mixed_reserve_cost)
        {
            evidence.corpus_exact.insert(hit.text.to_owned());
        }
    }
    compound::prefer_standard(&mut hits);
    if evidence.pinyin_only && !japanese_context && !chinese_page.is_empty() {
        let mut variants = HashMap::<&str, &Hit<'_>>::new();
        for hit in hits.iter().filter(|hit| {
            hit.source == CandidateSource::PinyinOnly
                && hit.text.chars().count() > 1
                && hit.text.chars().all(is_han)
        }) {
            let matches_chinese = chinese_page.iter().any(|entry| {
                entry.text != hit.text
                    && hit
                        .text
                        .chars()
                        .map(crate::variants::simplify)
                        .eq(entry.text.chars())
            });
            if matches_chinese || evidence.pinyin_names.contains(hit.text) {
                let best = variants.entry(hit.text).or_insert(hit);
                if order(hit) < order(best) {
                    *best = hit;
                }
            }
        }
        let mut variants: Vec<_> = variants.into_values().collect();
        variants.sort_unstable_by_key(|hit| order(hit));
        evidence
            .pinyin_variants
            .extend(variants.into_iter().map(|hit| {
                candidate(
                    hit.text,
                    Language::Japanese,
                    hit.reading.unwrap_or(hit.text),
                    hit.source,
                    -(hit.rank.1 as f32),
                    keys.len(),
                )
            }));
    }
    let prefix_limit = limit;
    let limit = if full_tail { usize::MAX } else { limit };
    let memo_key = (!paged && limit <= 16 && keys.len() == 1).then(|| MemoKey {
        key: keys.as_bytes()[0],
        limit,
        prefix_penalty: config.prefix,
        parsing_penalty: config.parsing,
    });
    let local_prefixes;
    let prefixes = match (lexicon, cache, memo_key) {
        (Some(lexicon), _, Some(key)) => {
            cached_prefixes = memo.get(key, None, || {
                PrefixHits::collect(lexicon, keys, readings, config, prefix_limit)
                    .ranked
                    .into_iter()
                    .map(OwnedPrefix::from)
                    .collect()
            });
            local_prefixes = PrefixHits {
                limit,
                ranked: cached_prefixes.iter().map(OwnedPrefix::view).collect(),
            };
            Some(&local_prefixes)
        }
        (Some(lexicon), Some(cache), None) => {
            if cache.as_ref().is_none_or(|hits| {
                hits.limit < prefix_limit || hits.limit == usize::MAX && prefix_limit != usize::MAX
            }) {
                *cache = Some(PrefixHits::collect(
                    lexicon,
                    keys,
                    readings,
                    config,
                    prefix_limit,
                ));
            }
            cache.as_ref()
        }
        (Some(lexicon), None, None) => {
            local_prefixes = PrefixHits::collect(lexicon, keys, readings, config, prefix_limit);
            Some(&local_prefixes)
        }
        (None, _, _) => None,
    };
    if prefix_limit != usize::MAX
        && let (Some(lexicon), Some(prefixes)) = (lexicon, prefixes)
        && !prefixes.ranked.is_empty()
    {
        hits.extend(prefixes.ranked.iter().map(|prefix| prefix.hit()));
        retain_page_spellings(&mut hits, &order, limit, fallbacks);
        // A selected spelling may have another reading far below the cutoff,
        // or its primary hit may have come from an exact, mixed, or loanword lookup.
        let wanted: HashSet<_> = hits
            .iter()
            .map(|hit| hit.text)
            .chain(fallbacks.into_iter().flatten())
            .collect();
        let alternates = || {
            prefix_words(lexicon, keys, readings)
                .filter(|(_, word)| {
                    wanted.contains(word.surface)
                        && dictionary_spelling(word.surface, word.reading, word.rank_cost)
                })
                .map(|(cost, word)| prefix_order(config, cost, &word))
                .filter(|prefix| !prefixes.ranked.contains(prefix))
        };
        if let Some(key) = memo_key {
            cached_alternates = memo.get(key, Some(&wanted), || {
                alternates().map(OwnedPrefix::from).collect()
            });
            hits.extend(cached_alternates.iter().map(|prefix| prefix.view().hit()));
        } else {
            hits.extend(alternates().map(Prefix::hit));
        }
    } else if limit != usize::MAX {
        retain_page_spellings(&mut hits, &order, limit, fallbacks);
    }
    hits.sort_unstable_by_key(&order);
    // A loanword can also occur in Sudachi. Keep its better rank and attach the
    // source spelling even when the main lexicon supplied the first hit.
    let mut annotations = HashMap::new();
    for hit in &hits {
        if let Some(note) = &hit.annotation {
            annotations.entry(hit.text).or_insert_with(|| note.clone());
        }
    }
    let mut output: Vec<Candidate> = Vec::new();
    let mut seen = HashMap::<&str, usize>::new();
    if let Some(reading) = readings.iter().find(|reading| {
        consumed(reading, keys)
            && reading
                .incomplete
                .as_ref()
                .is_none_or(|span| &keys[span.clone()] == "n")
    }) {
        let hira = reading.hiragana.clone();
        let kata = hiragana_to_katakana(&hira);
        evidence.kana_fallback = Some(if looks_like_loanword(&hira) {
            [kata, hira]
        } else {
            [hira, kata]
        });
    }
    // Leave room for script conversions, including any supplied by the lexicon.
    // With a one-result limit preserve the best dictionary hit.
    let (common, rare) =
        hits.split_at(hits.partition_point(|hit| hit.source != CandidateSource::RareMixedReading));
    // A caller explicitly requesting the whole lane needs a full output list.
    // Merge its ordered dictionary prefixes without building a second hit array.
    let mut all_prefixes = prefixes
        .filter(|_| prefix_limit == usize::MAX)
        .into_iter()
        .flat_map(|hits| hits.ranked.iter().map(|prefix| prefix.hit()))
        .peekable();
    let mut common = common.iter().peekable();
    loop {
        let prefix;
        let hit = if all_prefixes
            .peek()
            .is_some_and(|prefix| common.peek().is_none_or(|hit| order(prefix) < order(hit)))
        {
            prefix = all_prefixes.next().expect("peeked prefix");
            &prefix
        } else if let Some(hit) = common.next() {
            hit
        } else {
            break;
        };
        let is_fallback = fallbacks.is_some_and(|forms| forms.contains(&hit.text));
        let missing_forms = fallbacks.map_or(0, |forms| {
            forms
                .iter()
                .filter(|form| !seen.contains_key(**form))
                .count()
        });
        if !seen.contains_key(hit.text)
            && (output.len() == limit
                || !paged
                    && !output.is_empty()
                    && !is_fallback
                    && limit - output.len() <= missing_forms)
        {
            continue;
        }
        let reading = hit
            .reading
            .map_or_else(|| katakana_to_hiragana(hit.text), str::to_owned);
        let index = seen.get(hit.text).copied().unwrap_or(output.len());
        // The leading spelling can have both name and ordinary word origins.
        // Corpus-derived counts in the dictionary are in units of 1/1024.
        if index == 0 {
            evidence.common_reading |= !hit.proper_name
                && hit.rank.4 <= -(32 * 1024)
                && matches!(
                    hit.rank.2,
                    Match::Exact | Match::Mixed | Match::Auxiliary | Match::Loanword | Match::Loose
                );
        }
        if index < output.len() {
            output[index].add_origin(crate::CandidateOrigin {
                language: Language::Japanese,
                reading,
                source: hit.source,
                annotation: hit.annotation.clone(),
            });
        } else {
            evidence.prefix |= hit.rank.2 == Match::Prefix;
            let mut entry = candidate(
                hit.text,
                Language::Japanese,
                &reading,
                hit.source,
                -(hit.rank.1 as f32),
                keys.len(),
            );
            entry.annotation = hit
                .annotation
                .clone()
                .or_else(|| annotations.remove(hit.text));
            seen.insert(hit.text, output.len());
            output.push(entry);
        }
    }
    if let (Some(reading), Some(forms)) = (kana, fallbacks) {
        for form in forms {
            if output.len() < limit && !seen.contains_key(form) {
                output.push(candidate(
                    form,
                    Language::Japanese,
                    &reading.hiragana,
                    CandidateSource::Kana,
                    0.0,
                    keys.len(),
                ));
                seen.insert(form, output.len() - 1);
            }
        }
    }
    for hit in rare {
        if output.len() == limit {
            break;
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = seen.entry(hit.text) {
            entry.insert(output.len());
            output.push(candidate(
                hit.text,
                Language::Japanese,
                hit.reading.expect("mixed hits have readings"),
                hit.source,
                -(hit.rank.1 as f32),
                keys.len(),
            ));
        }
    }
    (output, originals, evidence)
}

fn retain_page_spellings<'a>(
    hits: &mut Vec<Hit<'a>>,
    order: &impl Fn(&Hit<'a>) -> HitOrder<'a>,
    limit: usize,
    fallbacks: Option<[&str; 2]>,
) {
    let mut cutoff = limit;
    while cutoff < hits.len() {
        hits.select_nth_unstable_by_key(cutoff, order);
        let selected: HashSet<_> = hits[..cutoff].iter().map(|hit| hit.text).collect();
        if selected.len() >= limit {
            hits.retain(|hit| {
                selected.contains(hit.text)
                    || fallbacks.is_some_and(|forms| forms.contains(&hit.text))
            });
            break;
        }
        cutoff = cutoff.saturating_mul(2);
    }
}

fn add_romaji_composed_hits(
    keys: &str,
    readings: &[Reading],
    lexicon: Dictionary<'_>,
    bigrams: Option<Dictionary<'_>>,
    config: &JapaneseRankingConfig,
    composed: &mut Vec<ComposedHit>,
) {
    for reading in readings.iter().filter(|reading| consumed(reading, keys)) {
        for (stem, suffix) in
            auxiliary::splits(&reading.hiragana).filter(|(stem, _)| !stem.is_empty())
        {
            if let Ok(words) = lexicon.ja_exact(stem) {
                let strict = suffix.strict_romaji(reading);
                composed.extend(
                    words
                        .flatten()
                        .filter(|word| suffix.accepts(word))
                        .filter_map(|word| {
                            ComposedHit::new(
                                &word,
                                suffix,
                                reading.cost,
                                CandidateSource::Dictionary,
                                strict,
                                bigrams,
                                config,
                            )
                        }),
                );
            }
        }
    }
}

fn dictionary_spelling(surface: &str, reading: &str, rank_cost: i32) -> bool {
    let has_latin = surface.chars().any(|ch| ch.is_ascii_alphabetic()
        || matches!(ch, '\u{00c0}'..='\u{024f}' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}'));
    if has_latin
        && !surface
            .chars()
            .any(|ch| is_kana(ch) || crate::ranking::is_han(ch))
    {
        return false;
    }
    rank_cost < 0
        || !surface.chars().all(is_kana)
        || surface != reading && loose_key(surface) != loose_key(reading)
}

fn looks_like_loanword(reading: &str) -> bool {
    reading.contains(['ー', 'ゔ'])
        || [
            "てぃ", "でぃ", "ふぁ", "ふぃ", "ふぇ", "ふぉ", "うぃ", "うぇ", "うぉ", "しぇ", "じぇ",
            "ちぇ",
        ]
        .iter()
        .any(|part| reading.contains(part))
}

pub(super) fn consumed(reading: &Reading, keys: &str) -> bool {
    reading
        .kana_spans
        .last()
        .is_some_and(|span| span.end == keys.len())
}

fn add_loose_hits<'a>(
    keys: &str,
    readings: &[Reading],
    lexicon: Dictionary<'a>,
    config: &JapaneseRankingConfig,
    hits: &mut Vec<Hit<'a>>,
) {
    for reading in readings.iter().filter(|r| {
        consumed(r, keys)
            && r.incomplete
                .as_ref()
                .is_none_or(|tail| keys[tail.clone()].eq_ignore_ascii_case("n"))
    }) {
        let key = loose_key(&reading.hiragana);
        if key.is_empty() {
            continue;
        }
        let aliases = lexicon.ja_loose(&key).ok().into_iter().flatten();
        let canonical = (key != reading.hiragana)
            .then(|| lexicon.ja_exact(&key).ok())
            .flatten()
            .into_iter()
            .flatten();
        for word in aliases.chain(canonical).flatten() {
            if word.reading != reading.hiragana
                && dictionary_spelling(word.surface, word.reading, word.rank_cost)
            {
                hits.push(Hit {
                    text: word.surface,
                    reading: Some(word.reading),
                    rank: rank(config, Match::Loose, reading.cost, word.rank_cost),
                    source: CandidateSource::Dictionary,
                    annotation: None,
                    aligned: false,
                    proper_name: word.pos.starts_with("名詞,固有名詞,人名,"),
                });
            }
        }
    }
}

type LoanRank = (Match, usize, bool, bool);

fn add_loanword<'a>(
    by_kana: &mut HashMap<&'a str, (LoanRank, Loanword<'a>)>,
    word: Loanword<'a>,
    reading: &str,
    cost: usize,
) {
    let exact = std::iter::once(word.katakana)
        .chain(word.variants.split('|'))
        .any(|form| katakana_to_hiragana(form) == reading);
    let rank = (
        if exact { Match::Loanword } else { Match::Loose },
        cost,
        matches!(word.language, "" | "eng?"),
        !word.original_note.is_empty(),
    );
    let entry = by_kana.entry(word.katakana);
    match entry {
        std::collections::hash_map::Entry::Occupied(mut existing) => {
            if (word.original.is_empty(), rank)
                < (existing.get().1.original.is_empty(), existing.get().0)
            {
                existing.insert((rank, word));
            }
        }
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert((rank, word));
        }
    }
}

fn japanese_cost<T: Ord>(
    dicts: DictionarySet<'_>,
    kana: &str,
    score: impl Fn(i16, i32) -> T,
) -> Option<T> {
    dicts
        .get(Kind::Japanese)
        .and_then(|lexicon: Dictionary<'_>| lexicon.ja_exact(&katakana_to_hiragana(kana)).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|word| word.surface == kana)
        .map(|word| score(word.cost, word.rank_cost))
        .min()
}

fn loanword_hit<'a>(
    word: &Loanword<'a>,
    kind: Match,
    cost: usize,
    dicts: DictionarySet<'_>,
    config: &JapaneseRankingConfig,
    show_original: bool,
) -> Hit<'a> {
    Hit {
        text: word.katakana,
        reading: None,
        rank: rank(
            config,
            kind,
            cost,
            japanese_cost(dicts, word.katakana, |_, rank_cost| rank_cost).unwrap_or(65_536),
        ),
        source: if kind == Match::LoanwordByOriginal {
            CandidateSource::LoanwordByOriginal
        } else {
            CandidateSource::Loanword
        },
        aligned: false,
        annotation: show_original.then(|| annotation(word)).flatten(),
        proper_name: false,
    }
}

fn annotation(word: &Loanword<'_>) -> Option<String> {
    let label = match word.language {
        "" | "eng?" | "und" => "",
        "ara" => "阿拉伯",
        "zho" | "cmn" => "中",
        "deu" => "德",
        "eng" => "英",
        "fra" => "法",
        "ita" => "意",
        "jpn" => "日",
        "kor" => "韩",
        "lat" => "拉丁",
        "nld" => "荷",
        "por" => "葡",
        "rus" => "俄",
        "spa" => "西",
        language => language,
    };
    let source = if word.original.is_empty() {
        String::new()
    } else if label.is_empty() {
        word.original.to_owned()
    } else {
        format!("〔{label}〕{}", word.original)
    };
    let note = if word.wasei_eigo.is_empty() || matches!(word.wasei_eigo, "0" | "false") {
        source
    } else {
        format!("{source}〔和製英語〕")
    };
    (!note.is_empty()).then_some(note)
}
