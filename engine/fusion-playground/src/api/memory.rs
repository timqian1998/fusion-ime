use std::{
    env, fs, io,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use fusion_core::{CandidateSource, ranking::MemoryIssue};

use super::{
    App, BAD_REQUEST, Candidate, Error, InputMode, Language, Request, Response, Value, json,
};

const TRANSFER_ERROR: Error = Error("500 Internal Server Error", "无法读写临时 TSV 文件。");

impl App {
    pub(super) fn memory_action(&self, path: &str, request: &Request) -> Result<Response, Error> {
        match (request.method.as_str(), path) {
            ("GET", "/api/memory") => {
                self.memory.poll_status_revision();
                let status = self.memory.status();
                let mut entries = self.memory.learning_entries();
                entries.sort_by(|a, b| b.last_used_unix.total_cmp(&a.last_used_unix));
                Ok(Response::json(json!({
                    "entries": entries,
                    "status": {
                        "file_attached": status.file_attached,
                        "incognito": status.incognito,
                        "last_error": status.last_error.map(|failure| json!({
                            "issue": issue_json(failure.issue),
                            "unix_milliseconds": failure.unix_milliseconds,
                            "consecutive_failures": failure.consecutive_failures,
                        })),
                    },
                })))
            }
            ("POST", "/api/memory") => {
                let data: Value = serde_json::from_slice(&request.body).map_err(|_| BAD_REQUEST)?;
                let result = match data["action"].as_str() {
                    Some("incognito") => {
                        self.memory
                            .set_incognito(data["enabled"].as_bool().ok_or(BAD_REQUEST)?);
                        json!({})
                    }
                    Some("delete") | Some("clear") if self.memory.incognito() => {
                        return Err(Error("409 Conflict", "请先关闭无痕模式。"));
                    }
                    Some("delete") => {
                        let field = |name| {
                            data.get(name)
                                .and_then(Value::as_str)
                                .filter(|value| !value.is_empty())
                                .ok_or(BAD_REQUEST)
                        };
                        let is_full_pinyin = field("scheme")? == "quanpin";
                        let mode = if is_full_pinyin {
                            InputMode::FullPinyin
                        } else {
                            InputMode::Shuangpin {
                                scheme_id: field("scheme")?.into(),
                            }
                        };
                        let keys = field("keys")?;
                        let candidate = Candidate {
                            text: field("text")?.into(),
                            language: Language::Other,
                            reading: String::new(),
                            source: CandidateSource::UserDictionary,
                            score: 0.0,
                            covered_keys: keys.len(),
                            annotation: None,
                            alternate_origins: Vec::new(),
                        };
                        edit_json(self.memory.delete(&mode, keys, &candidate))
                    }
                    Some("clear") => edit_json(self.memory.clear().map(|()| true)),
                    Some("retry") => {
                        json!({"issue": self.memory.retry_persistence().err().map(issue_json)})
                    }
                    _ => return Err(BAD_REQUEST),
                };
                Ok(Response::json(result))
            }
            ("POST", "/api/memory/import") => {
                let transfer = Transfer::new().map_err(|_| TRANSFER_ERROR)?;
                fs::write(&transfer.file, &request.body).map_err(|_| TRANSFER_ERROR)?;
                let report = self.memory.import_tsv_report(&transfer.file);
                Ok(Response::json(json!({
                    "added": report.added, "merged": report.merged, "skipped": report.skipped,
                    "first_issue": report.first_issue.map(issue_json), "error": report.error.map(issue_json),
                })))
            }
            ("GET", "/api/memory/export") => {
                let transfer = Transfer::new().map_err(|_| TRANSFER_ERROR)?;
                let report = self.memory.export_tsv_report(&transfer.file);
                if let Some(issue) = report.error {
                    return Err(Error("409 Conflict", issue.message));
                }
                let data = fs::read(&transfer.file).map_err(|_| TRANSFER_ERROR)?;
                Ok(
                    Response::data("text/tab-separated-values; charset=utf-8", data)
                        .download("playground-memory.tsv"),
                )
            }
            _ => Err(Error("405 Method Not Allowed", "此地址不支持该请求方式。")),
        }
    }
}

fn issue_json(issue: MemoryIssue) -> Value {
    json!({"code": issue.code as u32, "message": issue.message, "line": issue.line})
}

fn edit_json(result: io::Result<bool>) -> Value {
    match result {
        Ok(changed) => json!({"changed": changed}),
        Err(_) => json!({"error": "无法修改学习记录。"}),
    }
}

struct Transfer {
    directory: PathBuf,
    file: PathBuf,
}

impl Transfer {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let directory =
                env::temp_dir().join(format!("fusion-playground-tsv-{}-{id}", std::process::id()));
            match fs::create_dir(&directory) {
                Ok(()) => {
                    return Ok(Self {
                        file: directory.join("memory.tsv"),
                        directory,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        let _ = fs::remove_dir(&self.directory);
    }
}
