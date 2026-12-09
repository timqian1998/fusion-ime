use std::{collections::BTreeMap, fmt::Write, io, sync::Arc};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use super::{
    APP_CAPACITY, KEY_CAPACITY, Row, Selections, USER_WORD_CAPACITY, increment, store, weight,
};

pub(super) const DAY: f64 = 24.0 * 60.0 * 60.0;
pub(super) const MAX_AGE: f64 = 365.0 * DAY;
const DELETE_AGE: f64 = 366.0 * DAY;
const TAIL: usize = 16;
const DELETE_BYTES: usize = 96 * 1024;

pub(super) fn valid_time(at: f64) -> bool {
    (0.0..=253_402_300_799.0).contains(&at)
}

/// The original aggregate and a short tail of exactly timed increments.
/// Negative timestamps in the tail denote unconfirmed auto-word observations.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct History {
    base: (f64, f64, f32, bool), // first time, last time, count, pending
    tail: Vec<f64>,
}

// Fixed-width hex keeps a full journal below the 4 MiB ceiling even when
// every record reaches the 2 KiB limit. Floats round trip bit for bit.
impl Serialize for History {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut hex = String::with_capacity(42 + self.tail.len() * 16);
        let (first, last, count, pending) = self.base;
        write!(
            &mut hex,
            "{:016x}{:016x}{:08x}{:02x}",
            first.to_bits(),
            last.to_bits(),
            count.to_bits(),
            u8::from(pending)
        )
        .expect("String writes cannot fail");
        for at in &self.tail {
            write!(&mut hex, "{:016x}", at.to_bits()).expect("String writes cannot fail");
        }
        serializer.serialize_str(&hex)
    }
}

impl<'de> Deserialize<'de> for History {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let hex = String::deserialize(deserializer)?;
        let invalid = || de::Error::custom("invalid sync count history");
        let length = hex.len();
        if !(58..=42 + 16 * TAIL).contains(&length)
            || !(length - 42).is_multiple_of(16)
            || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(invalid());
        }
        let bits = |start, end| u64::from_str_radix(&hex[start..end], 16).map_err(|_| invalid());
        let pending = match &hex[40..42] {
            "00" => false,
            "01" => true,
            _ => return Err(invalid()),
        };
        let base = (
            f64::from_bits(bits(0, 16)?),
            f64::from_bits(bits(16, 32)?),
            f32::from_bits(bits(32, 40)? as u32),
            pending,
        );
        let tail = (42..length)
            .step_by(16)
            .map(|start| bits(start, start + 16).map(f64::from_bits))
            .collect::<Result<_, _>>()?;
        Ok(Self { base, tail })
    }
}

impl History {
    pub(super) fn append(
        history: &Option<Box<Self>>,
        old_at: f64,
        count: f32,
        old_pending: bool,
        new_at: f64,
        pending: bool,
    ) -> Box<Self> {
        let mut next = history.clone().unwrap_or_else(|| {
            Box::new(Self {
                base: (old_at, old_at, count, old_pending),
                tail: Vec::new(),
            })
        });
        if next.tail.len() == TAIL {
            let at = next.tail.remove(0).abs();
            next.base.2 = increment(next.base.2, next.base.1, at);
            next.base.1 = at;
            next.base.3 = false;
        }
        next.tail.push(if pending { -new_at } else { new_at });
        next
    }

    pub(super) fn valid(&self, last: f64) -> bool {
        valid_time(self.base.0)
            && valid_time(self.base.1)
            && self.base.0 <= self.base.1
            && self.base.2 > 0.0
            && self.base.2 <= 32.0
            && (1..=TAIL).contains(&self.tail.len())
            && self.tail.iter().all(|at| valid_time(at.abs()))
            && self.tail[0].abs() >= self.base.1
            && self
                .tail
                .windows(2)
                .all(|pair| pair[0].abs() <= pair[1].abs())
            && self.tail.last().is_some_and(|at| at.abs() == last)
    }

    fn trim(mut self: Box<Self>, cutoff: f64) -> Option<(f32, bool, Option<Box<Self>>)> {
        if cutoff >= self.base.0 {
            let first = self.tail.partition_point(|at| at.abs() <= cutoff);
            self.tail.drain(..first);
            if self.tail.is_empty() {
                return None;
            }
            let first = self.tail.remove(0);
            self.base = (first.abs(), first.abs(), 1.0, first.is_sign_negative());
        }
        let (_, mut at, mut count, mut pending) = self.base;
        for next in &self.tail {
            count = increment(count, at, next.abs());
            at = next.abs();
            pending = false;
        }
        let history = (!self.tail.is_empty()).then_some(self);
        Some((count, pending, history))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Id {
    Selection(String, String, String), // keys, text, scheme
    App(String),
    Word(String, String, String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Delete {
    keys: String,
    text: String,
    scheme: String,
    at: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Tombstones {
    clear: Option<f64>,
    deletes: Vec<Delete>,
}

impl Tombstones {
    pub(super) fn clear(&mut self, at: f64) {
        let at = self.clear.map_or(at, |old| old.max(at));
        self.clear = Some(at);
        self.deletes.retain(|entry| entry.at > at);
    }

    pub(super) fn delete(
        &mut self,
        keys: &str,
        text: &str,
        scheme: &str,
        at: f64,
    ) -> io::Result<()> {
        self.expire(at);
        if self.clear.is_some_and(|clear| at <= clear) {
            return Ok(());
        }
        if let Some(old) = self
            .deletes
            .iter_mut()
            .find(|entry| entry.keys == keys && entry.text == text && entry.scheme == scheme)
        {
            old.at = old.at.max(at);
        } else {
            self.deletes.push(Delete {
                keys: keys.into(),
                text: text.into(),
                scheme: scheme.into(),
                at,
            });
        }
        if !self.valid() {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "sync deletion history is full",
            ));
        }
        Ok(())
    }

    pub(super) fn expire(&mut self, now: f64) {
        if self.clear.is_some_and(|at| now - at > DELETE_AGE) {
            self.clear = None;
        }
        self.deletes.retain(|entry| now - entry.at <= DELETE_AGE);
    }

    pub(super) fn valid(&self) -> bool {
        self.clear.is_none_or(valid_time)
            && self.deletes.iter().all(|entry| {
                valid_time(entry.at)
                    && !entry.keys.is_empty()
                    && !entry.text.is_empty()
                    && !entry.scheme.is_empty()
            })
            && serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= DELETE_BYTES)
    }
}

#[derive(Default)]
pub(super) struct Cutoffs {
    clear: Option<f64>,
    keys: BTreeMap<Id, f64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeviceData {
    pub(super) id: String,
    pub(super) version: u64,
    pub(super) deletions: Tombstones,
    pub(super) rows: Vec<Row>,
}

impl Cutoffs {
    pub(super) fn add(&mut self, tombstones: &Tombstones, now: f64) {
        if let Some(at) = tombstones.clear.filter(|at| now - at <= DELETE_AGE) {
            self.clear = Some(self.clear.map_or(at, |old| old.max(at)));
        }
        for entry in tombstones
            .deletes
            .iter()
            .filter(|entry| now - entry.at <= DELETE_AGE)
        {
            for key in [
                Id::Selection(entry.keys.clone(), entry.text.clone(), String::new()),
                Id::Word(entry.keys.clone(), entry.text.clone(), entry.scheme.clone()),
            ] {
                let at = self.keys.entry(key).or_insert(entry.at);
                *at = at.max(entry.at);
            }
        }
    }

    fn get(&self, id: &Id) -> f64 {
        let cutoff = match id {
            Id::Selection(keys, text, _) => {
                self.keys
                    .get(&Id::Selection(keys.clone(), text.clone(), String::new()))
            }
            _ => self.keys.get(id),
        };
        cutoff
            .copied()
            .unwrap_or(-1.0)
            .max(self.clear.unwrap_or(-1.0))
    }
}

impl Row {
    pub(super) fn id(&self) -> Id {
        match self {
            Self::Selection(keys, entry) => Id::Selection(
                keys.clone(),
                entry.value.text().unwrap_or_default().into(),
                entry.value.scheme.clone(),
            ),
            Self::App(id, _) => Id::App(id.clone()),
            Self::Word(word) => Id::Word(word.keys.clone(), word.text.clone(), word.scheme.clone()),
        }
    }

    fn count(&self) -> f32 {
        match self {
            Self::Selection(_, entry) => entry.count,
            Self::App(_, entry) => entry.count,
            Self::Word(word) => word.count,
        }
    }

    pub(super) fn history_mut(&mut self) -> &mut Option<Box<History>> {
        match self {
            Self::Selection(_, entry) => &mut entry.history,
            Self::App(_, entry) => &mut entry.history,
            Self::Word(word) => &mut word.history,
        }
    }

    fn after(mut self, cutoff: f64) -> Option<Self> {
        if self.timestamp() <= cutoff {
            return None;
        }
        if let Some(history) = self.history_mut().take() {
            let (count, pending, tail) = history.trim(cutoff)?;
            *self.history_mut() = tail;
            match &mut self {
                Self::Selection(_, entry) => entry.count = count,
                Self::App(_, entry) => entry.count = count,
                Self::Word(word) => {
                    word.count = count;
                    word.pending = pending;
                }
            }
        }
        Some(self)
    }

    fn add(self, other: Self) -> Self {
        let (mut newest, older) = if self.timestamp() > other.timestamp() {
            (self, other)
        } else {
            (other, self)
        };
        let count = older.count();
        match &mut newest {
            Self::Selection(_, entry) => entry.count += count,
            Self::App(_, entry) => entry.count += count,
            Self::Word(word) => {
                word.count += weight(count, older.timestamp(), word.last_used);
                word.pending = false;
            }
        }
        newest
    }
}

pub(super) struct Overlay {
    pub(super) effective: Selections,
    origins: Vec<Arc<DeviceData>>,
    peers: BTreeMap<Id, Row>,
    cuts: Cutoffs,
    own_id: Option<String>,
    now: f64,
}

impl Overlay {
    pub(super) fn new(origins: Vec<Arc<DeviceData>>, own_id: Option<String>, now: f64) -> Self {
        Self {
            origins,
            own_id,
            now,
            effective: Selections::default(),
            peers: BTreeMap::new(),
            cuts: Cutoffs::default(),
        }
    }

    fn cutoffs(&self, local: &Selections) -> Cutoffs {
        let mut cuts = Cutoffs::default();
        if let Some(own) = &local.deletions {
            cuts.add(own, self.now);
        }
        for origin in &self.origins {
            cuts.add(&origin.deletions, self.now);
        }
        cuts
    }

    pub(super) fn has_cuts(&self, local: &Selections) -> bool {
        let cuts = self.cutoffs(local);
        cuts.clear.is_some() || !cuts.keys.is_empty()
    }

    pub(super) fn prune_local(&self, local: &mut Selections) -> bool {
        let cuts = self.cutoffs(local);
        let mut edited = false;
        for original in local.rows().collect::<Vec<_>>() {
            let id = original.id();
            let cutoff = cuts.get(&id);
            let row = original.clone().after(cutoff);
            if row.as_ref() != Some(&original) {
                local.remove_id(&id);
                if let Some(row) = row {
                    local.insert(row, false, true, self.now);
                }
                edited = true;
            }
        }
        edited
    }

    pub(super) fn rebuild(&mut self, local: &Selections) {
        self.cuts = self.cutoffs(local);
        let mut merged = BTreeMap::new();
        self.peers.clear();
        let mut locals = Some(local.rows());
        let cut = |row: Row| {
            let id = row.id();
            row.after(self.cuts.get(&id).max(self.now - MAX_AGE))
                .map(|mut row| {
                    *row.history_mut() = None;
                    (id, row)
                })
        };
        for origin in &self.origins {
            if self.own_id.as_ref().is_some_and(|id| id < &origin.id)
                && let Some(rows) = locals.take()
            {
                for (id, row) in rows.filter_map(&cut) {
                    add(&mut merged, id, row);
                }
            }
            for (id, row) in origin.rows.iter().cloned().filter_map(&cut) {
                add(&mut self.peers, id.clone(), row.clone());
                add(&mut merged, id, row);
            }
        }
        if let Some(rows) = locals {
            for (id, row) in rows.filter_map(&cut) {
                add(&mut merged, id, row);
            }
        }
        let mut rows: Vec<_> = merged.into_iter().collect();
        rows.sort_unstable_by(|(a_id, a), (b_id, b)| {
            weight(b.count(), b.timestamp(), self.now)
                .total_cmp(&weight(a.count(), a.timestamp(), self.now))
                .then_with(|| b.timestamp().total_cmp(&a.timestamp()))
                .then_with(|| a_id.cmp(b_id))
        });
        let (mut keys, mut apps, mut words) = (0, 0, 0);
        self.effective = Selections::default();
        for (_, row) in rows {
            let (count, limit) = match row {
                Row::Selection(..) => (&mut keys, KEY_CAPACITY),
                Row::App(..) => (&mut apps, APP_CAPACITY),
                Row::Word(..) => (&mut words, USER_WORD_CAPACITY),
            };
            if *count < limit {
                *count += 1;
                self.effective.insert(row, false, true, self.now);
            }
        }
    }

    pub(super) fn update(&mut self, row: Row) {
        let id = row.id();
        self.effective.remove_id(&id);
        let peer = self.peers.get(&id);
        let row = row.after(self.cuts.get(&id).max(self.now - MAX_AGE));
        let merged = match (peer, row) {
            (Some(peer), Some(mut row)) => {
                *row.history_mut() = None;
                Some(peer.clone().add(row))
            }
            (Some(peer), None) => Some(peer.clone()),
            (None, row) => row,
        };
        if let Some(mut row) = merged {
            *row.history_mut() = None;
            self.effective.insert(row, false, true, self.now);
        }
    }
}

fn add(map: &mut BTreeMap<Id, Row>, id: Id, row: Row) {
    use std::collections::btree_map::Entry;
    match map.entry(id) {
        Entry::Occupied(mut entry) => {
            let combined = entry.get().clone().add(row);
            entry.insert(combined);
        }
        Entry::Vacant(entry) => {
            entry.insert(row);
        }
    }
}

pub(super) fn validate_rows(rows: &[Row]) -> io::Result<()> {
    let mut ids = std::collections::BTreeSet::new();
    let (mut keys, mut apps, mut words) = (0, 0, 0);
    for row in rows {
        match row {
            Row::Selection(..) => keys += 1,
            Row::App(..) => apps += 1,
            Row::Word(..) => words += 1,
        }
        if !row.valid() || !valid_time(row.timestamp()) || !ids.insert(row.id()) {
            return Err(store::invalid("invalid sync record"));
        }
    }
    if keys > KEY_CAPACITY || apps > APP_CAPACITY || words > USER_WORD_CAPACITY {
        return Err(store::invalid("too many sync records"));
    }
    Ok(())
}
