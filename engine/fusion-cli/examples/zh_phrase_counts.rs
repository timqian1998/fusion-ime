//! Offline counter for T83. Text input has one document per line and a space
//! between Han spans. Intermediate counts are packed into little-endian files.
use std::{
    collections::{HashMap, HashSet},
    env,
    error::Error,
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Counts = HashMap<u64, u64>;
const UNIGRAM: u32 = u32::MAX;
const UNKNOWN: u32 = u32::MAX - 1;
const NAME_OBSERVATION: u32 = u32::MAX - 2;
const FIRST_HAN: u32 = 0x3400;
const LAST_HAN: u32 = 0x9fff;

#[derive(Clone, Copy)]
struct Token {
    id: u32,
    score: f64,
}

struct Lexicon<'a> {
    words: Vec<&'a str>,
    roots: Vec<u32>,
    nodes: Vec<Node>,
}

#[derive(Default)]
struct Node {
    children: Vec<(char, u32)>,
    token: Option<Token>,
    observed_name: Option<u32>,
}

impl<'a> Lexicon<'a> {
    fn new(tsv: &'a str) -> Result<Self> {
        let mut weights = HashMap::<&str, f64>::new();
        let mut observed_names = HashSet::new();
        for line in tsv.lines().skip(1) {
            let mut fields = line.split('\t');
            let (Some(word), Some(reading), Some(weight), Some(source)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err("expected four lexicon columns".into());
            };
            if source.ends_with(";whole-input-only")
                || source == "wikidata-famous-people"
                || !word.chars().all(is_han)
                || word.chars().count() != reading.split_ascii_whitespace().count()
            {
                continue;
            }
            if source.ends_with(";observe-name") {
                observed_names.insert(word);
                continue;
            }
            let weight = weight.parse::<f64>()?;
            weights
                .entry(word)
                .and_modify(|old| *old = old.max(weight))
                .or_insert(weight);
        }
        let mut words: Vec<_> = weights.keys().copied().collect();
        words.extend(
            observed_names
                .iter()
                .filter(|word| !weights.contains_key(**word)),
        );
        words.sort_unstable();
        let mut roots = vec![0; (LAST_HAN - FIRST_HAN + 1) as usize];
        let mut nodes = vec![Node::default()];
        for (index, &word) in words.iter().enumerate() {
            let mut chars = word.chars().rev();
            let last = chars.next().ok_or("empty vocabulary word")?;
            let root = &mut roots[(last as u32 - FIRST_HAN) as usize];
            if *root == 0 {
                *root = nodes.len().try_into()?;
                nodes.push(Node::default());
            }
            let mut node = *root as usize;
            for ch in chars {
                match nodes[node]
                    .children
                    .binary_search_by_key(&ch, |pair| pair.0)
                {
                    Ok(index) => node = nodes[node].children[index].1 as usize,
                    Err(index) => {
                        let child = nodes.len().try_into()?;
                        nodes[node].children.insert(index, (ch, child));
                        nodes.push(Node::default());
                        node = child as usize;
                    }
                }
            }
            let id = index.try_into()?;
            if observed_names.contains(word) {
                nodes[node].observed_name = Some(id);
            }
            if let Some(weight) = weights.get(word) {
                nodes[node].token = Some(Token {
                    id,
                    score: weight.max(2e-9).ln(),
                });
            }
        }
        Ok(Self {
            words,
            roots,
            nodes,
        })
    }
}

fn is_han(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

#[derive(Default)]
struct Segmenter {
    characters: Vec<char>,
    best: Vec<(usize, Token, f64)>,
}

impl Segmenter {
    fn count(&mut self, span: &str, lexicon: &Lexicon<'_>, counts: &mut Counts) -> usize {
        self.characters.clear();
        self.characters.extend(span.chars());
        self.best.clear();
        self.best.push((
            0,
            Token {
                id: UNKNOWN,
                score: -22.0,
            },
            0.0,
        ));
        for (i, &last) in self.characters.iter().enumerate() {
            let mut node = lexicon
                .roots
                .get((last as u32).wrapping_sub(FIRST_HAN) as usize)
                .copied()
                .unwrap_or(0) as usize;
            let token = lexicon.nodes[node].token.unwrap_or(self.best[0].1);
            let mut best = (i, token, self.best[i].2 + token.score);
            for from in (0..i).rev() {
                let children = &lexicon.nodes[node].children;
                let Ok(index) =
                    children.binary_search_by_key(&self.characters[from], |pair| pair.0)
                else {
                    break;
                };
                node = children[index].1 as usize;
                if let Some(id) = lexicon.nodes[node].observed_name {
                    // Count raw Han substrings as an upper bound. Names observed here
                    // do not take part in segmentation or receive model transitions.
                    *counts.entry(key(NAME_OBSERVATION, id)).or_default() += 1;
                }
                if let Some(token) = lexicon.nodes[node].token {
                    let score = self.best[from].2 + token.score;
                    if score > best.2 || (score == best.2 && best.0 != i) {
                        best = (from, token, score);
                    }
                }
            }
            self.best.push(best);
        }
        let mut at = self.characters.len();
        let mut next = UNKNOWN;
        while at != 0 {
            let (start, token, _) = self.best[at];
            if token.id != UNKNOWN {
                *counts.entry(key(UNIGRAM, token.id)).or_default() += 1;
                if next != UNKNOWN {
                    *counts.entry(key(token.id, next)).or_default() += 1;
                }
            }
            next = token.id;
            at = start;
        }
        self.characters.len()
    }
}

fn key(previous: u32, next: u32) -> u64 {
    (u64::from(previous) << 32) | u64::from(next)
}

fn read_number(input: &mut impl Read) -> io::Result<u64> {
    let mut bytes = [0; 8];
    input.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn save(path: &str, han: u64, counts: &Counts) -> Result<()> {
    let target = Path::new(path);
    let temporary = target.with_extension("partial");
    let mut output = BufWriter::new(File::create(&temporary)?);
    output.write_all(&han.to_le_bytes())?;
    output.write_all(&(counts.len() as u64).to_le_bytes())?;
    let mut rows: Vec<_> = counts.iter().collect();
    rows.sort_unstable_by_key(|&(&key, _)| key);
    for (&key, &count) in rows {
        output.write_all(&key.to_le_bytes())?;
        output.write_all(&count.to_le_bytes())?;
    }
    output.flush()?;
    drop(output);
    fs::rename(temporary, target)?;
    Ok(())
}

fn load(path: &str, counts: &mut Counts, weight: u64) -> Result<u64> {
    let mut input = BufReader::with_capacity(1024 * 1024, File::open(path)?);
    let han = read_number(&mut input)?;
    let rows = read_number(&mut input)?;
    for _ in 0..rows {
        let key = read_number(&mut input)?;
        let value = read_number(&mut input)?;
        *counts.entry(key).or_default() += value * weight;
    }
    Ok(han)
}

fn train(lexicon: &Lexicon<'_>, input: &str, excluded: &str, output: &str) -> Result<()> {
    let excluded = fs::read_to_string(excluded)?;
    let excluded: HashSet<_> = excluded.lines().collect();
    let mut counts = Counts::new();
    let mut segmenter = Segmenter::default();
    let mut input = BufReader::new(File::open(input)?);
    let mut document = String::new();
    let (mut han, mut removed) = (0, 0);
    while input.read_line(&mut document)? != 0 {
        if document
            .split_ascii_whitespace()
            .any(|span| excluded.contains(span))
        {
            removed += 1;
        } else {
            for span in document.split_ascii_whitespace() {
                han += segmenter.count(span, lexicon, &mut counts) as u64;
            }
        }
        document.clear();
    }
    save(output, han, &counts)?;
    println!(
        "{han} Han, {} distinct n-grams, {removed} excluded records",
        counts.len()
    );
    Ok(())
}

fn merge(paths: &str, output: &str) -> Result<()> {
    let mut counts = Counts::new();
    let mut han = 0;
    for path in fs::read_to_string(paths)?.lines() {
        han += load(path, &mut counts, 1)?;
    }
    save(output, han, &counts)?;
    println!("{han} Han, {} distinct n-grams", counts.len());
    Ok(())
}

struct Pruning {
    legacy_weight: u64,
    cutoff: u64,
    pair_limit: usize,
}

fn export(
    lexicon: &Lexicon<'_>,
    web: &str,
    legacy: &str,
    pruning: Pruning,
    output: &str,
    unigram_output: &str,
) -> Result<()> {
    let mut counts = Counts::new();
    let han = load(web, &mut counts, 1)?;
    let mut unigrams = BufWriter::new(File::create(unigram_output)?);
    writeln!(unigrams, "word\tcount\than")?;
    for (id, word) in lexicon.words.iter().enumerate() {
        let id = id.try_into()?;
        if let Some(count) = counts
            .get(&key(UNIGRAM, id))
            .or_else(|| counts.get(&key(NAME_OBSERVATION, id)))
        {
            writeln!(unigrams, "{word}\t{count}\t{han}")?;
        }
    }
    unigrams.flush()?;
    load(legacy, &mut counts, pruning.legacy_weight)?;
    let mut pairs: Vec<_> = counts
        .iter()
        .filter_map(|(&id, &count)| {
            (((id >> 32) as u32) < NAME_OBSERVATION && count >= pruning.cutoff)
                .then_some((id, count))
        })
        .collect();
    let order = |a: &(u64, u64), b: &(u64, u64)| b.1.cmp(&a.1).then(a.0.cmp(&b.0));
    if pairs.len() > pruning.pair_limit {
        pairs.select_nth_unstable_by(pruning.pair_limit, order);
        pairs.truncate(pruning.pair_limit);
    }
    pairs.sort_unstable_by_key(|row| row.0);
    let total: u64 = lexicon
        .words
        .iter()
        .enumerate()
        .filter_map(|(id, _)| counts.get(&key(UNIGRAM, id as u32)))
        .sum();
    // Uniform stochastic rounding would break the compiler's marginal checks.
    // Choose a smaller legacy weight if the existing format would overflow.
    u32::try_from(total).map_err(|_| "weighted unigram total exceeds u32")?;
    let mut output = BufWriter::new(File::create(output)?);
    writeln!(output, "previous\tnext\tcount")?;
    for (id, word) in lexicon.words.iter().enumerate() {
        if let Some(count) = counts.get(&key(UNIGRAM, id.try_into()?)) {
            writeln!(output, "\t{word}\t{count}")?;
        }
    }
    for (id, count) in &pairs {
        let previous = lexicon.words[(id >> 32) as usize];
        let next = lexicon.words[*id as u32 as usize];
        writeln!(output, "{previous}\t{next}\t{count}")?;
    }
    output.flush()?;
    println!("{total} weighted tokens, {} retained pairs", pairs.len());
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [command, lexicon, input, excluded, output] if command == "count" => {
            train(&Lexicon::new(&fs::read_to_string(lexicon)?)?, input, excluded, output)
        }
        [command, paths, output] if command == "merge" => merge(paths, output),
        [command, lexicon, web, legacy, weight, cutoff, limit, output, unigram_output] if command == "export" => {
            let pruning = Pruning { legacy_weight: weight.parse()?, cutoff: cutoff.parse()?, pair_limit: limit.parse()? };
            export(&Lexicon::new(&fs::read_to_string(lexicon)?)?, web, legacy, pruning,
                   output, unigram_output)
        }
        _ => Err("use count LEXICON SPANS EXCLUDED OUT, merge FILE_LIST OUT, or export LEXICON WEB LEGACY WEIGHT CUTOFF LIMIT MODEL UNIGRAMS".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximum_probability_segmentation_counts_only_known_neighbors() {
        let lexicon = Lexicon::new(concat!(
            "word\tpinyin\tfrequency\tsource\n",
            "挤\tji\t0.001\tbase\n",
            "挤地\tji di\t0.9\twikidata-famous-people;observe-name\n",
            "地\tdi\t0.001\tbase\n",
            "铁\ttie\t0.001\tbase\n",
            "地铁\tdi tie\t0.0002\tbase\n",
            "挤地铁\tji di tie\t0.1\tbase;whole-input-only\n",
        ))
        .unwrap();
        let id = |word| lexicon.words.binary_search(&word).unwrap() as u32;
        let mut segmenter = Segmenter::default();
        let mut counts = Counts::new();
        assert_eq!(segmenter.count("挤地铁馫挤", &lexicon, &mut counts), 5);
        assert_eq!(counts[&key(UNIGRAM, id("挤"))], 2);
        assert_eq!(counts[&key(NAME_OBSERVATION, id("挤地"))], 1);
        assert!(!counts.contains_key(&key(UNIGRAM, id("挤地"))));
        assert_eq!(counts[&key(UNIGRAM, id("地铁"))], 1);
        assert_eq!(counts[&key(id("挤"), id("地铁"))], 1);
        assert!(!counts.contains_key(&key(id("地铁"), id("挤"))));
    }
}
