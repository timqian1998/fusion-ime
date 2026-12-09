use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

pub const EMPTY: u32 = u32::MAX;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub name: String,
    pub corpus: String,
    pub order: usize,
    pub minimum: usize,
    pub word_weight: f32,
    pub char_weight: f32,
    pub word_cost: f32,
}

struct Table {
    data: Vec<u8>,
    order: usize,
    children_offset: usize,
}

fn number(bytes: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(bytes[index..index + 4].try_into().unwrap())
}

impl Table {
    fn decode(data: Vec<u8>, order: usize) -> io::Result<Self> {
        if !(1..=4).contains(&order)
            || data.len() < 20
            || &data[..8] != b"T28NGRAM"
            || number(&data, 8) as usize != order
        {
            return Err(io::Error::other("invalid T28 table header"));
        }
        let children_offset = 20 + number(&data, 12) as usize * (order + 1) * 4;
        if children_offset + number(&data, 16) as usize * 8 != data.len() {
            return Err(io::Error::other("invalid T28 table length"));
        }
        Ok(Self {
            data,
            order,
            children_offset,
        })
    }

    fn counts(&self, history: &[u32], word: u32) -> (f32, f32, f32) {
        let width = (self.order + 1) * 4;
        let contexts = &self.data[20..self.children_offset];
        let children = &self.data[self.children_offset..];
        let mut rows = 0..contexts.len() / width;
        while !rows.is_empty() {
            let middle = (rows.start + rows.end) / 2;
            let row = middle * width;
            match (0..history.len())
                .map(|index| number(contexts, row + index * 4))
                .cmp(history.iter().copied())
            {
                std::cmp::Ordering::Less => rows.start = middle + 1,
                std::cmp::Ordering::Greater => rows.end = middle,
                std::cmp::Ordering::Equal => {
                    let index = row + history.len() * 4;
                    let start = number(contexts, index) as usize;
                    let end = if index + width + 4 <= contexts.len() {
                        number(contexts, index + width) as usize
                    } else {
                        children.len() / 8
                    };
                    let count = child_count(children, start, end, word);
                    return (
                        count as f32,
                        number(contexts, index + 4) as f32,
                        (end - start) as f32,
                    );
                }
            }
        }
        (0.0, 0.0, 0.0)
    }
}

fn child_count(data: &[u8], mut start: usize, mut end: usize, word: u32) -> u32 {
    while start < end {
        let middle = (start + end) / 2 * 8;
        match number(data, middle).cmp(&word) {
            std::cmp::Ordering::Less => start = middle / 8 + 1,
            std::cmp::Ordering::Greater => end = middle / 8,
            std::cmp::Ordering::Equal => return number(data, middle + 4),
        }
    }
    0
}

struct WittenBell(Vec<Table>, f32, f32);

impl WittenBell {
    fn load(
        dir: &Path,
        corpus: &str,
        order: usize,
        minimum: usize,
        vocabulary: usize,
        alpha: f32,
    ) -> io::Result<Self> {
        let tables = (1..=order)
            .map(|n| load_table(dir, corpus, n, if n == 1 { 1 } else { minimum }))
            .collect::<io::Result<Vec<_>>>()?;
        let (_, tokens, _) = tables[0].counts(&[], EMPTY);
        Ok(Self(tables, alpha, tokens + alpha * vocabulary as f32))
    }

    fn lift(&self, history: &[u32], next: u32) -> f32 {
        if history.is_empty() {
            return 0.0;
        }
        let unigram = (self.0[0].counts(&[], next).0 + self.1) / self.2;
        let mut prob = unigram;
        for (length, table) in (1..=history.len()).zip(&self.0[1..]) {
            let (count, tokens, types) = table.counts(&history[history.len() - length..], next);
            prob = interpolate(prob, count, tokens, types);
        }
        (prob / unigram).ln()
    }
}

fn interpolate(backoff: f32, count: f32, tokens: f32, types: f32) -> f32 {
    if types == 0.0 {
        backoff
    } else {
        (count + types * backoff) / (tokens + types)
    }
}

fn load_table(dir: &Path, corpus: &str, order: usize, minimum: usize) -> io::Result<Table> {
    let path = dir.join(format!("{corpus}-{order}-{minimum}.bin"));
    Table::decode(fs::read(path)?, order)
}

pub struct Model {
    control: Option<Table>,
    words: Option<WittenBell>,
    characters: Option<WittenBell>,
}

impl Model {
    pub fn load(dir: &Path, config: &Config, vocabulary: usize) -> io::Result<Self> {
        if config.corpus == "t27" {
            return Ok(Self {
                control: Some(load_table(dir, "t27", 2, 3)?),
                words: None,
                characters: None,
            });
        }
        Ok(Self {
            control: None,
            words: Some(WittenBell::load(
                dir,
                &config.corpus,
                config.order,
                config.minimum,
                vocabulary,
                0.1,
            )?),
            characters: (config.char_weight != 0.0)
                .then(|| WittenBell::load(dir, "char", 4, 3, 0x110000, 0.001))
                .transpose()?,
        })
    }

    pub fn bytes(&self) -> usize {
        self.control
            .iter()
            .chain(self.words.iter().chain(&self.characters).flat_map(|m| &m.0))
            .map(|table| table.data.len())
            .sum()
    }

    pub fn word_lift(
        &self,
        history: &[u32],
        boundary: Option<(u32, u32)>,
        next: u32,
        frequency: f32,
    ) -> f32 {
        if let Some(model) = &self.words {
            return model.lift(history, next);
        }
        let Some(&previous) = history.last() else {
            return 0.0;
        };
        let table = self.control.as_ref().unwrap();
        let (mut count, mut total, _) = table.counts(&[previous], next);
        if count == 0.0 {
            let Some((left, right)) = boundary else {
                return 0.0;
            };
            (count, total, _) = table.counts(&[left], right);
            count *= 0.5;
            total *= 0.5;
        }
        (count / (2500.0 * frequency.max(1e-12))).ln_1p() - (total / 2500.0).ln_1p()
    }

    pub fn character_lift(&self, window: &mut [u32; 3], text: &str) -> f32 {
        let Some(model) = &self.characters else {
            return 0.0;
        };
        let mut score = 0.0;
        for character in text.chars() {
            let id = u32::from(character);
            let start = window.iter().take_while(|&&id| id == EMPTY).count();
            score += model.lift(&window[start..], id);
            window.rotate_left(1);
            window[2] = id;
        }
        score
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn witten_bell_assigns_remaining_probability_to_the_lower_order() {
        let one = interpolate(0.3, 3.0, 4.0, 2.0);
        let two = interpolate(0.3, 1.0, 4.0, 2.0);
        let unseen = interpolate(0.4, 0.0, 4.0, 2.0);
        assert!((one + two + unseen - 1.0).abs() < 1e-6);
        assert_eq!(interpolate(unseen, 0.0, 0.0, 0.0), unseen);
    }

    #[test]
    fn reads_last_and_middle_contexts_without_crossing_child_ranges() {
        let mut data = b"T28NGRAM".to_vec();
        for n in [2u32, 2, 3, 1, 0, 6, 3, 2, 5, 4, 2, 9, 4, 4, 5] {
            data.extend(n.to_le_bytes());
        }
        let table = Table::decode(data, 2).unwrap();
        assert_eq!(table.counts(&[1], 9), (4.0, 6.0, 2.0));
        assert_eq!(table.counts(&[1], 8), (0.0, 6.0, 2.0));
        assert_eq!(table.counts(&[3], 4), (5.0, 5.0, 1.0));
        assert_eq!(table.counts(&[2], 4), (0.0, 0.0, 0.0));
    }
}
