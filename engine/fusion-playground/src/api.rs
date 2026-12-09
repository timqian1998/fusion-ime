use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Candidate, Engine, FuzzyPair, InputMode, Language, LanguageOptions, Settings,
    auxiliary::{Scheme as AuxScheme, Source as AuxSource, Table, TableFile, XIAOHE_FILENAME},
    candidates::page_range,
    composition::{Composition, Selection},
    dictionary::DictionarySet,
    pinyin::shuangpin_uses_key,
    ranking::{RankingMemory, RankingOptions},
    romaji,
};
use serde_json::{Value, json};

use crate::{
    dictionaries::Dictionaries,
    http::{BAD_REQUEST, Error, Request, Response},
};

mod memory;
mod session;

const MAX_KEYS: usize = fusion_session::MAX_KEYS;
const MAX_CONTEXT: usize = 256;
const CANDIDATE_LIMIT: usize = 9;
const FUZZY_OPTIONS: &[&str] = &[
    "z-zh",
    "c-ch",
    "s-sh",
    "n-l",
    "h-f",
    "r-l",
    "an-ang",
    "en-eng",
    "in-ing",
    "ian-iang",
    "uan-uang",
    "fa-hua",
    "fan-huan",
    "fang-huang",
    "fei-hui",
    "fen-hun",
    "feng-hong",
    "fo-huo",
    "fu-hu",
];
const FILE_ERROR: Error = Error("500 Internal Server Error", "无法读取或写入本机反馈文件。");

pub struct App {
    pub authority: String,
    schemes: Vec<(String, String)>,
    dictionaries: Dictionaries,
    auxiliary: Mutex<(TableFile, u64)>,
    memory: RankingMemory,
    sessions: session::Sessions,
    feedback: Mutex<FeedbackFile>,
}

impl App {
    pub fn maintain_memory(&self) {
        if let Err(error) = self.memory.maintain() {
            eprintln!("Fusion IME memory maintenance: {error}");
        }
    }

    pub fn new(home: &Path, address: SocketAddr, memory_file: Option<&Path>) -> Self {
        let authority = if address.port() == 80 {
            address.ip().to_string()
        } else {
            address.to_string()
        };
        let memory = RankingMemory::default();
        if let Some(path) = memory_file {
            // The engine retains the failure and schedules recovery when possible.
            let _ = memory.set_file(Some(path));
        }
        Self {
            authority,
            schemes: schemes(),
            dictionaries: Dictionaries::new(home),
            auxiliary: Mutex::new((
                TableFile::new(home.join("playground").join(XIAOHE_FILENAME)),
                0,
            )),
            memory,
            sessions: session::Sessions::default(),
            feedback: Mutex::new(FeedbackFile(home.join("feedback/feedback.jsonl"))),
        }
    }

    pub fn route(&self, request: Request) -> Response {
        self.handle(request).unwrap_or_else(Response::error)
    }

    fn auxiliary_for(&self, inputs: &Inputs<'_>) -> (Option<Arc<Table>>, u64) {
        if inputs.aux != Some(AuxScheme::Xiaohe) {
            return (None, 0);
        }
        let (file, revision) = &mut *self.auxiliary.lock().expect("auxiliary table cache lock");
        if file.refresh() {
            *revision = revision.wrapping_add(1);
        }
        (file.table(), *revision)
    }

    fn handle(&self, request: Request) -> Result<Response, Error> {
        let (path, query) = request
            .target
            .split_once('?')
            .unwrap_or((&request.target, ""));
        match (request.method.as_str(), path) {
            ("GET", "/") => Ok(Response::data(
                "text/html; charset=utf-8",
                include_str!("../web/index.html"),
            )),
            ("GET", "/app.css") => Ok(Response::data(
                "text/css; charset=utf-8",
                include_str!("../web/app.css"),
            )),
            ("GET", "/app.js") => Ok(Response::data(
                "text/javascript; charset=utf-8",
                include_str!("../web/app.js"),
            )),
            ("GET", "/api/schemes") => Ok(Response::json(self.options())),
            ("GET", "/api/query") => {
                let fields = query_fields(query)?;
                let inputs = Inputs::from_query(&fields, &self.schemes)?;
                Ok(Response::json(query_result(
                    &inputs,
                    self.dictionaries.get(inputs.dict, inputs.languages),
                    &self.memory,
                    self.auxiliary_for(&inputs).0,
                )))
            }
            ("POST", "/api/session") => {
                let fields = query_fields(query)?;
                let inputs = Inputs::from_query(&fields, &self.schemes)?;
                let posted = serde_json::from_slice(&request.body).map_err(|_| BAD_REQUEST)?;
                Ok(Response::json(self.session_action(&inputs, &posted)?))
            }
            ("POST", "/api/selection") => {
                let fields = query_fields(query)?;
                let inputs = Inputs::from_query(&fields, &self.schemes)?;
                let posted: Value =
                    serde_json::from_slice(&request.body).map_err(|_| BAD_REQUEST)?;
                Ok(Response::json(self.update_composition(&inputs, &posted)?))
            }
            (_, "/api/memory" | "/api/memory/import" | "/api/memory/export") => {
                self.memory_action(path, &request)
            }
            ("GET", "/api/feedback" | "/api/feedback/export") => {
                let data = self
                    .feedback
                    .lock()
                    .map_err(|_| FILE_ERROR)?
                    .read()
                    .map_err(|_| FILE_ERROR)?;
                let response = Response::data("application/x-ndjson; charset=utf-8", data);
                Ok(if path.ends_with("/export") {
                    response.download("feedback.jsonl")
                } else {
                    response
                })
            }
            ("POST", "/api/feedback") => {
                let posted: Value =
                    serde_json::from_slice(&request.body).map_err(|_| BAD_REQUEST)?;
                let mut record = feedback_record(&posted, &self.schemes)?;
                let dict = record["settings"]["dict"].as_str().ok_or(BAD_REQUEST)?;
                let languages = feedback_languages(&record["settings"])?;
                record["settings"]["effective_dict"] =
                    self.dictionaries.get(dict, languages).1["effective"].clone();
                self.feedback
                    .lock()
                    .map_err(|_| FILE_ERROR)?
                    .append(&record)
                    .map_err(|_| FILE_ERROR)?;
                Ok(Response::created(json!({"saved": true})))
            }
            (
                _,
                "/"
                | "/app.css"
                | "/app.js"
                | "/api/schemes"
                | "/api/query"
                | "/api/session"
                | "/api/selection"
                | "/api/feedback"
                | "/api/feedback/export",
            ) => Err(Error("405 Method Not Allowed", "此地址不支持该请求方式。")),
            _ => Err(Error("404 Not Found", "没有这个页面。")),
        }
    }

    fn update_composition(&self, inputs: &Inputs<'_>, posted: &Value) -> Result<Value, Error> {
        let mut composition: Composition = match posted.get("composition") {
            Some(state) => serde_json::from_value(state.clone()).map_err(|_| BAD_REQUEST)?,
            None => {
                let mut state = Composition::default();
                for key in inputs.keys.chars() {
                    state.push(key);
                }
                state
            }
        };
        if !valid_keys(composition.keys())
            || composition.remaining_keys() != inputs.keys
            || composition.selected_text() != inputs.selected
        {
            return Err(BAD_REQUEST);
        }
        let mut committed = None;
        let mut recorded = false;
        match posted
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("select")
        {
            "backspace" => composition.backspace(),
            "cancel" => composition.cancel(),
            "enter" => committed = Some(composition.enter()),
            "select" => {
                let text = posted["text"].as_str().ok_or(BAD_REQUEST)?;
                let language = posted["language"].as_str().ok_or(BAD_REQUEST)?;
                let allow_learning = match posted.get("allow_learning") {
                    None => true,
                    Some(value) => value.as_bool().ok_or(BAD_REQUEST)?,
                };
                let mut engine =
                    Engine::with_ranking_memory(inputs.engine_settings(), self.memory.clone());
                engine.set_xiaohe_auxiliary(self.auxiliary_for(inputs).0);
                let (pack, _) = self.dictionaries.get(inputs.dict, inputs.languages);
                engine.attach_dictionaries(
                    pack.as_deref()
                        .map_or_else(DictionarySet::default, DictionaryPack::views),
                );
                let ranked = inputs.candidates(&engine);
                let candidate = ranked.candidates[inputs.page_range(&ranked.candidates)]
                    .iter()
                    .find(|c| c.text == text && language_id(c.language) == language)
                    .ok_or(BAD_REQUEST)?;
                if let Selection::Commit(commit) =
                    composition.select(candidate.clone()).ok_or(BAD_REQUEST)?
                {
                    committed = Some(commit.text());
                    engine.record_composition(&commit, allow_learning);
                    recorded = allow_learning && !self.memory.incognito();
                }
            }
            _ => return Err(BAD_REQUEST),
        }
        Ok(json!({
            "selected": composition.selected_text(),
            "remaining": composition.remaining_keys(),
            "composition": composition,
            "committed": committed,
            "recorded": recorded,
        }))
    }

    fn options(&self) -> Value {
        let schemes: Vec<_> = self
            .schemes
            .iter()
            .map(|(id, name)| {
                let paging_keys: String = ['-', '=']
                    .into_iter()
                    .filter(|&key| !shuangpin_uses_key(id, key))
                    .collect();
                json!({"id": id, "name": name, "paging_keys": paging_keys})
            })
            .collect();
        let fuzzy: Vec<_> = FUZZY_OPTIONS
            .iter()
            .filter_map(|&id| {
                FuzzyPair::from_name(id)?;
                let (left, right) = id.split_once('-')?;
                Some(json!({"id": id, "name": format!("{left} / {right}")}))
            })
            .collect();
        json!({
            "schemes": schemes,
            "fuzzy": fuzzy,
            "dictionary": {"requested": "full"},
            "max_keys": MAX_KEYS,
            "max_context": MAX_CONTEXT,
        })
    }
}

fn schemes() -> Vec<(String, String)> {
    let source: Value = serde_json::from_str(include_str!("../../../data/shuangpin_schemes.json"))
        .expect("valid embedded shuangpin data");
    let mut options = vec![("quanpin".into(), "全拼".into())];
    options.extend(
        source["schemes"]
            .as_array()
            .expect("scheme list")
            .iter()
            .map(|scheme| {
                (
                    scheme["id"].as_str().expect("scheme id").into(),
                    scheme["name"].as_str().expect("scheme name").into(),
                )
            }),
    );
    options
}

fn query_fields(query: &str) -> Result<BTreeMap<String, String>, Error> {
    let mut fields = BTreeMap::new();
    if query.is_empty() {
        return Ok(fields);
    }
    for item in query.split('&') {
        let (key, value) = item.split_once('=').ok_or(BAD_REQUEST)?;
        let key = percent_decode(key)?;
        if !matches!(
            key.as_str(),
            "keys"
                | "context"
                | "selected"
                | "scheme"
                | "fuzzy"
                | "aux"
                | "show_shape_codes"
                | "autocorrect"
                | "japanese"
                | "english"
                | "dict"
                | "force"
                | "page"
        ) || fields.insert(key, percent_decode(value)?).is_some()
        {
            return Err(BAD_REQUEST);
        }
    }
    Ok(fields)
}

fn percent_decode(input: &str) -> Result<String, Error> {
    let mut decoded = Vec::with_capacity(input.len());
    let mut input = input.bytes();
    while let Some(byte) = input.next() {
        decoded.push(match byte {
            b'+' => b' ',
            b'%' => {
                let mut next_hex = || {
                    input
                        .next()
                        .and_then(|byte| char::from(byte).to_digit(16))
                        .ok_or(BAD_REQUEST)
                };
                ((next_hex()? << 4) | next_hex()?) as u8
            }
            _ => byte,
        });
    }
    String::from_utf8(decoded).map_err(|_| BAD_REQUEST)
}

struct Inputs<'a> {
    keys: &'a str,
    context: &'a str,
    selected: &'a str,
    scheme: &'a str,
    fuzzy: Vec<&'a str>,
    aux: Option<AuxScheme>,
    show_shape_codes: bool,
    autocorrect: bool,
    languages: LanguageOptions,
    dict: &'a str,
    force: Option<Language>,
    page: usize,
}

impl<'a> Inputs<'a> {
    fn from_query(
        fields: &'a BTreeMap<String, String>,
        options: &[(String, String)],
    ) -> Result<Self, Error> {
        let get = |key| fields.get(key).map(String::as_str);
        let enabled = |key| match get(key) {
            None | Some("1") => Ok(true),
            Some("0") => Ok(false),
            _ => Err(BAD_REQUEST),
        };
        Self {
            keys: get("keys").unwrap_or_default(),
            context: get("context").unwrap_or_default(),
            selected: get("selected").unwrap_or_default(),
            scheme: get("scheme").unwrap_or("quanpin"),
            fuzzy: get("fuzzy")
                .filter(|text| !text.is_empty())
                .map_or_else(Vec::new, |text| text.split(',').collect()),
            aux: match get("aux") {
                None | Some("0" | "off") => None,
                Some("1" | "radical") => Some(AuxScheme::Radical),
                Some("xiaohe") => Some(AuxScheme::Xiaohe),
                _ => return Err(BAD_REQUEST),
            },
            show_shape_codes: match get("show_shape_codes") {
                None | Some("0") => false,
                Some("1") => true,
                _ => return Err(BAD_REQUEST),
            },
            autocorrect: enabled("autocorrect")?,
            languages: LanguageOptions {
                japanese: enabled("japanese")?,
                english: enabled("english")?,
            },
            dict: get("dict").unwrap_or("full"),
            force: forced_language(get("force"))?,
            page: get("page")
                .unwrap_or("1")
                .parse()
                .map_err(|_| BAD_REQUEST)?,
        }
        .validate(options)
    }

    fn validate(self, options: &[(String, String)]) -> Result<Self, Error> {
        if !valid_keys(self.keys)
            || self.context.chars().count() > MAX_CONTEXT
            || self.context.contains('\0')
            || self.selected.chars().count() > MAX_CONTEXT
            || self.selected.contains('\0')
            || !options.iter().any(|(id, _)| id == self.scheme)
            || !matches!(self.dict, "fixtures" | "full")
            || self.page == 0
        {
            return Err(Error("400 Bad Request", "按键、上下文或设置无效。"));
        }
        for (index, &name) in self.fuzzy.iter().enumerate() {
            if FuzzyPair::from_name(name).is_none() || self.fuzzy[..index].contains(&name) {
                return Err(Error("400 Bad Request", "模糊音选项无效或重复。"));
            }
        }
        Ok(self)
    }

    fn engine_settings(&self) -> Settings {
        let mut settings = Settings {
            input_mode: if self.scheme == "quanpin" {
                InputMode::FullPinyin
            } else {
                InputMode::Shuangpin {
                    scheme_id: self.scheme.into(),
                }
            },
            fuzzy_pairs: self
                .fuzzy
                .iter()
                .filter_map(|name| FuzzyPair::from_name(name))
                .collect(),
            autocorrect: self.autocorrect,
            languages: self.languages,
            ..Settings::default()
        };
        settings.pinyin.auxiliary.enabled = self.aux.is_some();
        settings.pinyin.auxiliary.scheme = self.aux.unwrap_or_default();
        settings.pinyin.auxiliary.show_shape_codes = self.show_shape_codes;
        settings
    }

    fn page_range(&self, entries: &[Candidate]) -> std::ops::Range<usize> {
        page_range(entries, self.page - 1, CANDIDATE_LIMIT)
    }

    fn ranking_options(&self) -> RankingOptions<'_> {
        RankingOptions {
            forced_language: self.force,
            ..RankingOptions::default()
        }
    }

    fn candidates(&self, engine: &Engine<'_>) -> fusion_core::ranking::RankedCandidates {
        engine.candidate_page_with_prefix(
            self.keys,
            self.context,
            self.ranking_options(),
            self.selected,
            self.page - 1,
        )
    }
}

fn valid_keys(keys: &str) -> bool {
    keys.len() <= MAX_KEYS && keys.bytes().all(|byte| byte.is_ascii_graphic())
}

fn forced_language(value: Option<&str>) -> Result<Option<Language>, Error> {
    match value {
        None | Some("") => Ok(None),
        Some("zh") => Ok(Some(Language::Chinese)),
        Some("ja") => Ok(Some(Language::Japanese)),
        Some("en") => Ok(Some(Language::English)),
        _ => Err(BAD_REQUEST),
    }
}

fn query_result(
    inputs: &Inputs<'_>,
    (dictionaries, dictionary): (Option<std::sync::Arc<DictionaryPack>>, Value),
    memory: &RankingMemory,
    auxiliary: Option<Arc<Table>>,
) -> Value {
    let mut engine = Engine::with_ranking_memory(inputs.engine_settings(), memory.clone());
    engine.set_xiaohe_auxiliary(auxiliary);
    engine.attach_dictionaries(
        dictionaries
            .as_deref()
            .map_or_else(DictionarySet::default, DictionaryPack::views),
    );
    let start = Instant::now();
    let mut ranked = inputs.candidates(&engine);
    let elapsed = start.elapsed().as_micros();
    let pinyin = engine
        .parse_pinyin(inputs.keys)
        .map(|lattice| lattice.top_paths(5));
    let romaji = if inputs.languages.japanese {
        romaji::parse_with_limit(inputs.keys, 5)
    } else {
        Ok(Vec::new())
    };

    let pinyin = match pinyin {
        Ok(paths) => {
            let paths: Vec<_> = paths.iter().map(|path| {
                let syllables: Vec<_> = path.edges.iter().map(|edge| edge.syllable).collect();
                let edges: Vec<_> = path.edges.iter().map(|edge| json!({
                    "start": edge.start, "end": edge.end, "kind": format!("{:?}", edge.kind),
                    "auxiliary": edge.auxiliary.map(|aux| aux.keys),
                })).collect();
                json!({"segmentation": syllables.join(" "), "syllables": syllables, "cost": path.cost, "edges": edges})
            }).collect();
            json!({"paths": paths})
        }
        Err(_) => json!({"paths": [], "message": "拼音方案的配置无效。"}),
    };
    let romaji = match romaji {
        Ok(readings) => {
            let readings: Vec<_> = readings.iter().map(|reading| json!({
                "hiragana": reading.hiragana, "cost": reading.cost,
                "incomplete": reading.incomplete.as_ref().map(|span| [span.start, span.end]),
            })).collect();
            json!({"readings": readings})
        }
        Err(error) => {
            json!({"readings": [], "message": format!("第 {} 键无法按罗马字读通。", error.offset + 1)})
        }
    };
    let range = inputs.page_range(&ranked.candidates);
    let page = |lane: &[Candidate]| {
        lane[inputs.page_range(lane)]
            .iter()
            .map(candidate_json)
            .collect::<Vec<_>>()
    };
    let lanes_json = json!({
        "zh": page(&ranked.lanes.zh),
        "ja": page(&ranked.lanes.ja),
        "en": page(&ranked.lanes.en),
    });
    let candidates = page(&ranked.candidates);
    let feedback_candidates: Vec<_> = ranked
        .candidates
        .iter()
        .take(5)
        .map(candidate_json)
        .collect();
    let has_next = ranked.candidates.len() > range.end;
    ranked.explanation.placements = ranked.explanation.placements[range].to_vec();
    json!({
        "candidates": candidates,
        "feedback_candidates": feedback_candidates,
        "page": inputs.page,
        "has_next": has_next,
        "candidate_message": candidates.is_empty().then_some("当前没有候选。可按回车上屏原样按键。"),
        "lanes": lanes_json,
        "lanes_has_next": {
            "zh": ranked.lanes.zh.len() > inputs.page_range(&ranked.lanes.zh).end,
            "ja": ranked.lanes.ja.len() > inputs.page_range(&ranked.lanes.ja).end,
            "en": ranked.lanes.en.len() > inputs.page_range(&ranked.lanes.en).end,
        },
        "ranking": ranked.explanation,
        "raw_input": engine.raw_input_candidate(inputs.keys).as_ref().map(candidate_json),
        "pinyin": pinyin,
        "romaji": romaji,
        "dictionary": dictionary,
        "auxiliary": auxiliary_status(engine.auxiliary_source()),
        "elapsed_us": elapsed,
    })
}

fn auxiliary_status(source: AuxSource) -> Value {
    let (source, message) = match source {
        AuxSource::Off => ("off", None),
        AuxSource::Radical => ("radical", None),
        AuxSource::Xiaohe => ("xiaohe", None),
        AuxSource::RadicalFallback => (
            "radical_fallback",
            Some(
                "小鹤形码表未导入或无法读取，暂用部首。请将码表导入到 FUSION_IME_HOME/playground/aux_xiaohe.tsv。",
            ),
        ),
    };
    json!({"source": source, "message": message})
}

fn language_id(language: Language) -> &'static str {
    match language {
        Language::Chinese => "zh",
        Language::Japanese => "ja",
        Language::English => "en",
        Language::Other => "other",
    }
}

fn candidate_json(candidate: &Candidate) -> Value {
    json!({
        "text": candidate.text, "language": language_id(candidate.language), "reading": candidate.reading,
        "source": format!("{:?}", candidate.source), "score": candidate.score,
        "covered_keys": candidate.covered_keys,
        "annotation": candidate.annotation, "is_english_word": candidate.is_english_word(),
        "origins": candidate.origins().collect::<Vec<_>>(),
    })
}

fn feedback_languages(settings: &Value) -> Result<LanguageOptions, Error> {
    let enabled = |key| {
        settings
            .get(key)
            .map_or(Ok(true), |value| value.as_bool().ok_or(BAD_REQUEST))
    };
    Ok(LanguageOptions {
        japanese: enabled("japanese")?,
        english: enabled("english")?,
    })
}

fn feedback_record(posted: &Value, options: &[(String, String)]) -> Result<Value, Error> {
    fn field(value: &Value) -> Result<&str, Error> {
        value.as_str().ok_or(BAD_REQUEST)
    }
    let settings = &posted["settings"];
    let aux_enabled = settings["aux"].as_bool().ok_or(BAD_REQUEST)?;
    let aux_scheme = match settings.get("aux_scheme") {
        None | Some(Value::Null) => AuxScheme::Radical,
        Some(value) => match field(value)? {
            "radical" => AuxScheme::Radical,
            "xiaohe" => AuxScheme::Xiaohe,
            _ => return Err(BAD_REQUEST),
        },
    };
    let input = Inputs {
        keys: field(&posted["keys"])?,
        context: field(&posted["context"])?,
        selected: "",
        scheme: field(&settings["scheme"])?,
        fuzzy: settings["fuzzy"]
            .as_array()
            .ok_or(BAD_REQUEST)?
            .iter()
            .map(field)
            .collect::<Result<_, _>>()?,
        aux: aux_enabled.then_some(aux_scheme),
        show_shape_codes: false,
        autocorrect: match settings.get("autocorrect") {
            None => true,
            Some(value) => value.as_bool().ok_or(BAD_REQUEST)?,
        },
        languages: feedback_languages(settings)?,
        dict: field(&settings["dict"])?,
        force: match settings.get("force") {
            None | Some(Value::Null) => None,
            Some(value) => forced_language(Some(field(value)?))?,
        },
        page: 1,
    }
    .validate(options)?;
    let expected = field(&posted["expected"])?.trim();
    let note = field(&posted["note"])?.trim();
    let candidates = posted["candidates"].as_array().ok_or(BAD_REQUEST)?;
    if input.keys.is_empty()
        || expected.is_empty()
        || expected.chars().count() > 256
        || note.chars().count() > 1000
        || candidates.len() > 5
        || candidates.iter().any(|candidate| {
            candidate["text"].as_str().is_none()
                || !matches!(
                    candidate["language"].as_str(),
                    Some("zh" | "ja" | "en" | "other")
                )
        })
    {
        return Err(Error(
            "400 Bad Request",
            "请填写期望结果，并检查反馈字段的长度。",
        ));
    }
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(json!({
        "version": 1, "created_at_unix_ms": created.as_millis(),
        "keys": input.keys, "context": input.context,
        "settings": {"scheme": input.scheme, "fuzzy": input.fuzzy, "aux": input.aux.is_some(), "aux_scheme": input.aux, "autocorrect": input.autocorrect,
            "japanese": input.languages.japanese, "english": input.languages.english, "dict": input.dict, "force": input.force},
        "candidates": candidates, "expected": expected, "note": note,
    }))
}

struct FeedbackFile(PathBuf);

impl FeedbackFile {
    fn append(&self, record: &Value) -> io::Result<()> {
        let parent = self.0.parent().expect("feedback directory");
        fs::create_dir_all(parent)?;
        let mut file = OpenOptions::new().create(true).append(true).open(&self.0)?;
        let mut line = record.to_string();
        line.push('\n');
        file.write_all(line.as_bytes())
    }

    fn read(&self) -> io::Result<Vec<u8>> {
        match fs::read(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_context_and_settings() {
        let fields = query_fields("keys=Za%3B%27%5B-&context=%E6%97%A5%E6%9C%AC%E8%AA%9E+%26&scheme=xiaohe&aux=1&fuzzy=z-zh%2Can-ang&dict=full").unwrap();
        let input = Inputs::from_query(&fields, &schemes()).unwrap();
        assert_eq!(input.keys, "Za;'[-");
        assert_eq!(input.context, "日本語 &");
        assert_eq!(input.aux, Some(AuxScheme::Radical));
        assert_eq!(input.fuzzy, ["z-zh", "an-ang"]);
        assert_eq!(input.dict, "full");
    }

    #[test]
    fn rejects_bad_fields() {
        let options = schemes();
        for query in [
            "keys=%Q0",
            "keys=%FF",
            "keys=%1",
            "keys=ni&keys=hao",
            "other=ni",
        ] {
            assert!(query_fields(query).is_err());
        }
        for query in [
            "keys=%E6%97%A5",
            "context=%00",
            "scheme=unknown",
            "fuzzy=z-zh,z-zh",
            "fuzzy=other",
            "dict=../full",
            "aux=yes",
            "force=other",
        ] {
            assert!(Inputs::from_query(&query_fields(query).unwrap(), &options).is_err());
        }
        let long = "a".repeat(MAX_KEYS + 1);
        assert!(
            Inputs::from_query(&query_fields(&format!("keys={long}")).unwrap(), &options).is_err()
        );
    }

    #[test]
    fn json_preserves_candidate_annotation_and_language() {
        let candidate = Candidate {
            text: "アルバイト".into(),
            language: Language::Japanese,
            reading: "あるばいと".into(),
            source: fusion_core::CandidateSource::Loanword,
            score: 1.0,
            covered_keys: 8,
            annotation: Some("〔德〕Arbeit".into()),
            alternate_origins: Vec::new(),
        };
        let value = candidate_json(&candidate);
        assert_eq!(value["language"], "ja");
        assert_eq!(value["annotation"], "〔德〕Arbeit");
        let fields = query_fields("keys=konnichiha").unwrap();
        let input = Inputs::from_query(&fields, &schemes()).unwrap();
        let result = query_result(&input, (None, Value::Null), &RankingMemory::default(), None);
        assert_eq!(result["romaji"]["readings"][0]["hiragana"], "こんにちは");
        assert_eq!(result["lanes"]["ja"][0]["text"], "こんにちは");
        assert!(result["elapsed_us"].is_number());
    }

    #[test]
    fn feedback_appends_valid_json_lines() {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent = std::env::temp_dir();
        let mut retries = 7;
        let directory = loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                "fusion-playground-feedback-{}-{now}-{id}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && retries > 0 => {
                    retries -= 1;
                }
                Err(error) => panic!("failed to create {}: {error}", path.display()),
            }
        };
        let file = FeedbackFile(directory.join("feedback/feedback.jsonl"));
        assert!(file.read().unwrap().is_empty());
        let posted = json!({
            "keys": "made", "context": "日本語で", "settings": {"scheme": "quanpin", "fuzzy": [], "aux": false, "dict": "fixtures"},
            "candidates": [], "expected": "まで", "note": "第 1 行\n第 2 行",
        });
        let record = feedback_record(&posted, &schemes()).unwrap();
        file.append(&record).unwrap();
        file.append(&record).unwrap();
        let log = String::from_utf8(file.read().unwrap()).unwrap();
        let records: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(records, [record.clone(), record]);
        assert_eq!(records[0]["context"], "日本語で");
        assert_eq!(records[0]["expected"], "まで");
        let mut invalid = posted;
        invalid["expected"] = json!("  ");
        assert!(feedback_record(&invalid, &schemes()).is_err());
        fs::remove_file(&file.0).unwrap();
        fs::remove_dir(file.0.parent().unwrap()).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
