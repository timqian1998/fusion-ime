use std::{
    env,
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

struct Server {
    process: Child,
    home: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = fs::remove_dir_all(&self.home);
    }
}

#[test]
fn trial_language_settings_filter_queries_and_romaji_diagnostics() {
    let (_server, address) = start_server();
    let query = |path: &str| {
        let (header, body) = request(address, path, None);
        assert!(header.starts_with("HTTP/1.1 200"), "{header}");
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let enabled = query("/api/query?keys=tsunami&dict=fixtures");
    assert_eq!(enabled["candidates"][0]["language"], "ja");
    let without_japanese = query("/api/query?keys=tsunami&dict=fixtures&japanese=0&force=ja");
    assert!(
        without_japanese["lanes"]["ja"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        without_japanese["romaji"]["readings"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let only_chinese = query("/api/query?keys=zhongguo&dict=fixtures&english=0&japanese=0");
    assert_eq!(only_chinese["candidates"][0]["text"], "中国");
    assert!(
        only_chinese["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["language"] == "zh")
    );
}

#[test]
fn trial_uses_imported_auxiliary_table_and_reports_fallback() {
    let (server, address) = start_server();
    let query = |mode| {
        let (header, body) = request(
            address,
            &format!("/api/query?keys=ycj&scheme=xiaohe&dict=fixtures&japanese=0&aux={mode}"),
            None,
        );
        assert!(header.starts_with("HTTP/1.1 200"), "{header}");
        serde_json::from_str::<Value>(&body).unwrap()
    };
    assert_eq!(query("off")["auxiliary"]["source"], "off");
    let radical = query("1");
    assert_eq!(radical["auxiliary"]["source"], "radical");
    assert_eq!(radical["candidates"][0]["text"], "钥");
    let missing = query("xiaohe");
    assert_eq!(missing["auxiliary"]["source"], "radical_fallback");
    assert!(
        missing["auxiliary"]["message"]
            .as_str()
            .unwrap()
            .contains("暂用部首")
    );
    assert_eq!(missing["candidates"], radical["candidates"]);

    let path = server.home.join("playground/aux_xiaohe.tsv");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut table = String::from("咬\tqx\n咬\tjy\n咬\tjk\n咬\tzz\n咬\tJK\n");
    for c in ('一'..).take(2_000).filter(|&c| c != '咬') {
        writeln!(table, "{c}\taa").unwrap();
    }
    fs::write(&path, table).unwrap();
    let loaded = query("xiaohe");
    assert_eq!(loaded["auxiliary"]["source"], "xiaohe");
    assert_eq!(loaded["candidates"][0]["text"], "咬");

    let session = |key| {
        let posted = json!({"id": "xiaohe", "action": "key", "key": key});
        let (header, body) = request(
            address,
            "/api/session?scheme=xiaohe&dict=fixtures&japanese=0&aux=xiaohe&show_shape_codes=1",
            Some(&posted.to_string()),
        );
        assert!(header.starts_with("HTTP/1.1 200"), "{header}");
        serde_json::from_str::<Value>(&body).unwrap()
    };
    for key in ["y", "c", "j"] {
        let view = session(key);
        assert_eq!(view["commit"], "");
        if key == "j" {
            assert_eq!(view["auxiliary"]["source"], "xiaohe");
            assert_eq!(view["candidates"][0]["text"], "咬");
            assert_eq!(view["candidates"][0]["shape_note"], "jk/jy/qx");
        }
        if key == "c" {
            let candidate = view["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["text"] == "钥")
                .unwrap();
            assert!(candidate["shape_note"].is_null());
        }
    }
    fs::write(path, "damaged\n").unwrap();
    assert_eq!(query("xiaohe")["auxiliary"]["source"], "radical_fallback");
}

fn request(address: SocketAddr, target: &str, body: Option<&str>) -> (String, String) {
    request_body(
        address,
        target,
        body.map(|body| ("application/json", body.as_bytes())),
    )
}

fn request_body(
    address: SocketAddr,
    target: &str,
    body: Option<(&str, &[u8])>,
) -> (String, String) {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    if let Some((content_type, body)) = body {
        write!(stream, "POST {target} HTTP/1.1\r\nHost: {address}\r\nOrigin: http://{address}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n", body.len()).unwrap();
        stream.write_all(body).unwrap();
    } else {
        write!(stream, "GET {target} HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
    }
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let (header, body) = reply.split_once("\r\n\r\n").unwrap();
    (header.into(), body.into())
}

fn start_server() -> (Server, SocketAddr) {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let parent = env::temp_dir();
    let mut retries = 7;
    let home = loop {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(
            "fusion-playground-server-{}-{time}-{id}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(error) if error.kind() == ErrorKind::AlreadyExists && retries > 0 => {
                retries -= 1;
            }
            Err(error) => panic!("failed to create {}: {error}", path.display()),
        }
    };
    let (process, address) = spawn_server(&home, &[]);
    (Server { process, home }, address)
}

fn spawn_server(home: &Path, options: &[&str]) -> (Child, SocketAddr) {
    let mut process = Command::new(env!("CARGO_BIN_EXE_fusion-playground"))
        .args(["--port", "0"])
        .args(options)
        .current_dir(home)
        .env("FUSION_IME_HOME", home)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(process.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    let address: SocketAddr = url
        .trim()
        .strip_prefix("http://")
        .unwrap()
        .trim_end_matches('/')
        .parse()
        .unwrap();
    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
    (process, address)
}

impl Server {
    fn restart(&mut self, options: &[&str]) -> SocketAddr {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
        let (process, address) = spawn_server(&self.home, options);
        self.process = process;
        address
    }
}

#[test]
#[ignore = "run by scripts/check with Node.js"]
fn browser_keyboard() {
    let (_server, address) = start_server();
    let status = Command::new("node")
        .args(["--test", "--test-isolation=none", "tests/keyboard.test.js"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("FUSION_PLAYGROUND_TEST_URL", format!("http://{address}/"))
        .status()
        .expect("Node.js is required for the playground keyboard tests");
    assert!(status.success());
}

struct Typing {
    address: SocketAddr,
    id: &'static str,
    scheme: &'static str,
    dict: &'static str,
    autocorrect: bool,
    allow_learning: bool,
    context: &'static str,
}

impl Typing {
    fn new(address: SocketAddr, id: &'static str) -> Self {
        Self {
            address,
            id,
            scheme: "quanpin",
            dict: "fixtures",
            autocorrect: true,
            allow_learning: true,
            context: "",
        }
    }

    fn post(&self, mut data: Value) -> Value {
        data["id"] = json!(self.id);
        data["allow_learning"] = json!(self.allow_learning);
        let context = self
            .context
            .bytes()
            .fold(String::new(), |mut encoded, byte| {
                write!(encoded, "%{byte:02X}").unwrap();
                encoded
            });
        let url = format!(
            "/api/session?scheme={}&dict={}&autocorrect={}&context={context}",
            self.scheme,
            self.dict,
            u8::from(self.autocorrect)
        );
        let (header, body) = request(self.address, &url, Some(&data.to_string()));
        assert!(header.starts_with("HTTP/1.1 200"), "{header}: {body}");
        serde_json::from_str(&body).unwrap()
    }

    fn key(&self, key: &str) -> Value {
        self.post(json!({"action": "key", "key": key}))
    }

    fn type_keys(&self, keys: &str) -> Value {
        let mut keys = keys.chars();
        let last = keys.next_back().unwrap();
        for key in keys {
            self.key(key.encode_utf8(&mut [0; 4]));
        }
        self.key(last.encode_utf8(&mut [0; 4]))
    }

    fn select(&self, view: &Value, text: &str) -> Value {
        let index = view["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .position(|candidate| candidate["text"] == text)
            .unwrap_or_else(|| panic!("{text} missing from {view}"));
        self.post(json!({"action": "select", "index": index}))
    }

    fn force(&self, language: &str) -> Value {
        (0..3)
            .map(|_| self.key("Tab"))
            .find(|view| view["forced_language"] == language)
            .expect("language with candidates")
    }
}

fn memory_api(address: SocketAddr, action: Option<Value>) -> Value {
    let body = action.map(|action| action.to_string());
    let (header, body) = request(address, "/api/memory", body.as_deref());
    assert!(header.starts_with("HTTP/1.1 200"), "{header}: {body}");
    serde_json::from_str(&body).unwrap()
}

fn upload(address: SocketAddr, bytes: &[u8]) -> Value {
    let (header, body) = request_body(
        address,
        "/api/memory/import",
        Some(("application/octet-stream", bytes)),
    );
    assert!(header.starts_with("HTTP/1.1 200"), "{header}: {body}");
    serde_json::from_str(&body).unwrap()
}

#[test]
fn learning_survives_restart_and_can_use_a_custom_or_in_memory_store() {
    let (mut server, address) = start_server();
    let typing = Typing::new(address, "learn");
    typing.select(&typing.type_keys("zhongguo"), "中国");
    assert!(server.home.join("playground/memory.log").is_file());

    let address = server.restart(&[]);
    let loaded = memory_api(address, None);
    assert_eq!(loaded["status"]["file_attached"], true);
    assert_eq!(loaded["entries"][0]["text"], "中国");
    assert_eq!(loaded["entries"][0]["kind"], "selection");
    assert_eq!(loaded["entries"][0]["count"].as_f64(), Some(1.0));
    assert!(loaded["entries"][0]["last_used_unix"].as_f64().unwrap() > 0.0);

    let address = server.restart(&["--memory-file", "custom memory.log"]);
    assert_eq!(memory_api(address, None)["entries"], json!([]));
    let typing = Typing::new(address, "learn-custom");
    typing.select(&typing.type_keys("ronghe"), "融合");
    assert!(server.home.join("custom memory.log").is_file());
    let address = server.restart(&["--memory-file", "custom memory.log"]);
    assert_eq!(memory_api(address, None)["entries"][0]["text"], "融合");

    let address = server.restart(&["--no-memory"]);
    assert_eq!(memory_api(address, None)["status"]["file_attached"], false);
    let typing = Typing::new(address, "learn-volatile");
    typing.select(&typing.type_keys("ronghe"), "融合");
    assert_eq!(memory_api(address, None)["entries"][0]["text"], "融合");
    let address = server.restart(&["--no-memory"]);
    assert_eq!(memory_api(address, None)["entries"], json!([]));
}

#[test]
fn memory_panel_edits_incognito_and_tsv_reports_use_the_shared_store() {
    let (mut server, address) = start_server();
    let typing = Typing::new(address, "learn");
    typing.select(&typing.type_keys("zhongguo"), "中国");
    let (header, exported) = request(address, "/api/memory/export", None);
    assert!(header.starts_with("HTTP/1.1 200"), "{header}");
    assert!(header.contains("Content-Disposition: attachment; filename=playground-memory.tsv"));
    let mut lines = exported.lines();
    let version = lines.next().unwrap();
    let columns = lines.next().unwrap();
    let original = lines.next().unwrap();
    let mut row: Vec<_> = original.split('\t').collect();
    row[6] = "4102444800";
    let newer = row.join("\t");
    let imported = format!(
        "{version}\n{columns}\n{newer}\nbad row\nword\t\"quanpin\"\t\"rongheshurufa\"\t\"融合输入法\"\t\"rong he shu ru fa\"\t2\t4102444800\t\"zh\"\t\t\n"
    );
    let result = upload(address, imported.as_bytes());
    assert_eq!(result["added"], 1);
    assert_eq!(result["merged"], 1);
    assert_eq!(result["skipped"], 1);
    assert_eq!(result["first_issue"]["line"], 4);
    assert_eq!(result["first_issue"]["code"], 4);
    assert!(result["error"].is_null());

    memory_api(
        address,
        Some(json!({"action": "incognito", "enabled": true})),
    );
    assert_eq!(memory_api(address, None)["status"]["incognito"], true);
    let journal = server.home.join("playground/memory.log");
    let saved = fs::read(&journal).unwrap();
    typing.select(&typing.type_keys("ronghe"), "融合");
    assert_eq!(
        memory_api(address, None)["entries"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(upload(address, exported.as_bytes())["error"]["code"], 6);
    assert!(
        request(address, "/api/memory/export", None)
            .0
            .starts_with("HTTP/1.1 409")
    );
    assert!(
        request(address, "/api/memory", Some(r#"{"action":"clear"}"#))
            .0
            .starts_with("HTTP/1.1 409")
    );
    assert_eq!(fs::read(&journal).unwrap(), saved);
    memory_api(
        address,
        Some(json!({"action": "incognito", "enabled": false})),
    );

    let result = memory_api(
        address,
        Some(json!({"action": "delete", "scheme": "quanpin", "keys": "zhongguo", "text": "中国"})),
    );
    assert_eq!(result["changed"], true);
    assert_eq!(
        memory_api(address, None)["entries"][0]["text"],
        "融合输入法"
    );
    assert_eq!(
        typing.type_keys("zhongguo")["candidates"][0]["text"],
        "中国"
    );
    assert_eq!(
        memory_api(address, Some(json!({"action": "clear"})))["changed"],
        true
    );
    assert_eq!(memory_api(address, None)["entries"], json!([]));
    let address = server.restart(&[]);
    assert_eq!(memory_api(address, None)["entries"], json!([]));
}

#[test]
fn memory_status_reports_write_failure_and_retry_preserves_learning() {
    let (mut server, address) = start_server();
    let typing = Typing::new(address, "learn");
    let view = typing.type_keys("zhongguo");
    let lock = server.home.join("playground/memory.log.lock");
    fs::create_dir_all(&lock).unwrap();
    assert_eq!(typing.select(&view, "中国")["memory_status_changed"], true);
    let failed = memory_api(address, None);
    let failure = &failed["status"]["last_error"];
    assert!(failure["issue"]["code"].is_number());
    assert!(failure["issue"]["message"].is_string());
    assert!(failure["unix_milliseconds"].is_number());
    assert!(failure["consecutive_failures"].as_u64().unwrap() >= 1);
    assert_eq!(failed["entries"][0]["text"], "中国");
    fs::remove_dir(&lock).unwrap();
    assert!(memory_api(address, Some(json!({"action": "retry"})))["issue"].is_null());
    assert!(memory_api(address, None)["status"]["last_error"].is_null());
    let address = server.restart(&[]);
    assert_eq!(memory_api(address, None)["entries"][0]["text"], "中国");
}

#[test]
fn autocorrect_setting_controls_queries_and_selection() {
    let (_server, address) = start_server();
    let (_, page) = request(address, "/", None);
    assert!(page.contains(r#"id="autocorrect" type="checkbox" checked"#));
    let target = "/api/query?keys=zhognguo&dict=fixtures";
    let (_, body) = request(address, target, None);
    let result: Value = serde_json::from_str(&body).unwrap();
    let first = &result["candidates"][0];
    assert_eq!(first["text"], "中国");
    assert_eq!(first["reading"], "zhong guo");
    assert_eq!(first["annotation"], "纠错 zhogn → zhong");
    assert_eq!(result["ranking"]["placements"][0], "autocorrect");
    let (_, body) = request(address, &format!("{target}&autocorrect=0"), None);
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_ne!(result["candidates"][0]["text"], "中国");
    let (header, _) = request(address, &format!("{target}&autocorrect=invalid"), None);
    assert!(header.starts_with("HTTP/1.1 400"));
    let mut page = Typing::new(address, "autocorrect");
    let view = page.type_keys("zhognguo");
    assert_eq!(view["candidates"][0]["annotation"], "纠错 zhogn → zhong");
    page.autocorrect = false;
    let view = page.post(json!({"action": "refresh"}));
    assert_eq!(view["remaining"], "zhognguo");
    assert_ne!(view["candidates"][0]["text"], "中国");
    page.autocorrect = true;
    let view = page.post(json!({"action": "refresh"}));
    let result = page.select(&view, "中国");
    assert_eq!(result["commit"], "中国");
}

#[test]
fn loopback_queries_and_feedback_use_real_http() {
    let (server, address) = start_server();
    let (header, page) = request(address, "/", None);
    assert!(header.starts_with("HTTP/1.1 200"));
    assert!(page.contains(r#"<div id="keys" tabindex="0" role="textbox" aria-readonly="true""#));
    assert!(page.contains(r#"<details class="options" open>"#));
    for query in [
        "keys=zhongguo",
        "keys=vsgo&scheme=xiaohe",
        "keys=vsgo&scheme=weiruan",
    ] {
        let (header, body) = request(address, &format!("/api/query?{query}"), None);
        assert!(header.starts_with("HTTP/1.1 200"));
        let result: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(result["pinyin"]["paths"][0]["segmentation"], "zhong guo");
        assert_eq!(result["lanes"]["zh"][0]["text"], "中国");
        assert_eq!(result["candidates"][0]["text"], "中国");
        assert_eq!(result["candidates"][0]["origins"][1]["language"], "ja");
        assert_eq!(result["dictionary"]["requested"], "full");
        assert_eq!(result["dictionary"]["effective"], "fixtures");
        assert!(
            result["dictionary"]["message"]
                .as_str()
                .unwrap()
                .contains("只有几千个词")
        );
        assert!(result["elapsed_us"].is_number());
    }
    let (_, body) = request(address, "/api/query?keys=zongguo&fuzzy=z-zh", None);
    let result: Value = serde_json::from_str(&body).unwrap();
    let chinese = &result["lanes"]["zh"][0];
    assert_eq!(chinese["text"], "中国");
    assert_eq!(chinese["annotation"], "模糊音 z/zh");
    assert_eq!(result["candidates"][0]["text"], chinese["text"]);
    assert_eq!(result["candidates"][0]["annotation"], chinese["annotation"]);
    let (_, body) = request(address, "/api/query?keys=chengri", None);
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["lanes"]["ja"][0]["text"], "承り");
    assert!(
        result["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["text"] == "承り")
    );
    let (_, body) = request(address, "/api/query?keys=chengri&dict=full", None);
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["dictionary"]["effective"], "fixtures");
    assert_eq!(result["lanes"]["ja"][0]["text"], "承り");
    let (_, body) = request(address, "/api/query?keys=jpgz&scheme=xiaohe", None);
    let first: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(first["candidates"][0]["text"], "结构");
    assert_eq!(first["candidates"][1]["text"], "解构");
    assert_eq!(first["candidates"][3]["text"], "結構");
    assert_eq!(first["ranking"]["placements"][3], "japanese_variant");
    assert_eq!(first["has_next"], true);
    let (_, body) = request(address, "/api/query?keys=jpgz&scheme=xiaohe&page=2", None);
    let second: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(second["page"], 2);
    assert!(
        second["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|candidate| first["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .all(|earlier| earlier["text"] != candidate["text"]))
    );
    let (_, repeated) = request(address, "/api/query?keys=jpgz&scheme=xiaohe", None);
    let repeated: Value = serde_json::from_str(&repeated).unwrap();
    assert_eq!(first["candidates"], repeated["candidates"]);
    for (keys, force) in [("ka", "ja"), ("xian", "zh")] {
        let mut seen = std::collections::HashSet::new();
        let mut page = 1;
        loop {
            let query = format!("keys={keys}&force={force}&page={page}");
            let (_, body) = request(address, &format!("/api/query?{query}"), None);
            let result: Value = serde_json::from_str(&body).unwrap();
            let candidates = result["candidates"].as_array().unwrap();
            assert!(!candidates.is_empty());
            for candidate in candidates {
                assert_eq!(candidate["language"], force);
                assert!(seen.insert(candidate["text"].as_str().unwrap().to_owned()));
            }
            if result["has_next"] == false {
                assert!(page > 1);
                assert!(result["lanes_has_next"][force] == false);
                if force == "zh" {
                    assert!(seen.contains("鱻"));
                }
                break;
            }
            page += 1;
        }
    }
    for keys in ["d", "D", "comp"] {
        let (_, body) = request(address, &format!("/api/query?keys={keys}"), None);
        let auto: Value = serde_json::from_str(&body).unwrap();
        assert!(
            auto["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["language"] != "en")
        );
    }
    let (_, body) = request(address, "/api/query?keys=work&force=en", None);
    let english: Value = serde_json::from_str(&body).unwrap();
    let english = english["candidates"].as_array().unwrap();
    assert_eq!(english[0]["text"], "work");
    assert!(!english[1..].is_empty());
    assert!(
        english[1..]
            .iter()
            .all(|c| c["language"] == "en" && c["source"] == "DictionaryPrefix")
    );
    let (_, body) = request(
        address,
        "/api/query?keys=made&context=%E3%81%93%E3%82%8C%E3%81%AF",
        None,
    );
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["candidates"][0]["text"], "まで");
    assert_eq!(result["ranking"]["context_language"], "ja");
    assert_eq!(result["ranking"]["language_order"][0], "ja");
    assert_eq!(result["raw_input"]["text"], "made");
    assert_eq!(result["raw_input"]["is_english_word"], false);
    for (force, first) in [("zh", "吗的"), ("ja", "まで"), ("en", "made")] {
        let (_, body) = request(
            address,
            &format!("/api/query?keys=made&force={force}"),
            None,
        );
        let result: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(result["candidates"][0]["text"], first);
        assert_eq!(result["ranking"]["winner_reason"], "forced_language");
    }
    let (_, body) = request(address, "/api/query?keys=made", None);
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["candidates"][0]["text"], "吗的");
    let page = Typing::new(address, "feedback");
    page.type_keys("made");
    let english = page.force("en");
    assert_eq!(page.select(&english, "made")["commit"], "made");
    let (_, body) = request(address, "/api/query?keys=made", None);
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["candidates"][0]["text"], "made");
    assert_eq!(result["candidates"][0]["is_english_word"], true);
    assert_eq!(result["ranking"]["winner_reason"], "selection_history");
    assert!(request(address, "/api/feedback", None).1.is_empty());
    let (_, body) = request(address, "/api/schemes", None);
    let catalog: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(catalog["dictionary"]["requested"], "full");
    assert!(
        catalog["schemes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|scheme| scheme["id"] == "weiruan")
    );
    assert!(
        catalog["fuzzy"]
            .as_array()
            .unwrap()
            .iter()
            .any(|option| option["id"] == "z-zh")
    );
    assert!(
        request(address, "/../Cargo.toml", None)
            .0
            .starts_with("HTTP/1.1 404")
    );

    let posted = json!({
        "keys": "made", "context": "これは", "settings": {"scheme": "quanpin", "dict": "full", "fuzzy": [], "aux": false},
        "candidates": [], "expected": "まで", "note": "集成测试"
    }).to_string();
    assert!(
        request(address, "/api/feedback", Some(&posted))
            .0
            .starts_with("HTTP/1.1 201")
    );
    let (_, listed) = request(address, "/api/feedback", None);
    let (headers, exported) = request(address, "/api/feedback/export", None);
    assert!(headers.contains("Content-Disposition: attachment; filename=feedback.jsonl"));
    assert_eq!(listed, exported);
    assert_eq!(
        listed,
        fs::read_to_string(server.home.join("feedback/feedback.jsonl")).unwrap()
    );
    let record: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(record["expected"], "まで");
    assert_ne!(record["settings"]["effective_dict"], "full");
}

#[test]
fn partial_selection_keeps_the_suffix_and_learns_completed_chinese_words() {
    let (_server, address) = start_server();
    for (original, scheme, covered) in [("xnhe", "xiaohe", 2), ("xiaohe", "quanpin", 4)] {
        let mut page = Typing::new(address, original);
        page.scheme = scheme;
        let select_small = |page: &Typing| {
            let first = page.type_keys(original);
            let small = first["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["text"] == "小")
                .unwrap();
            assert_eq!(small["covered_keys"], covered);
            let step = page.select(&first, "小");
            assert_eq!(step["selected"], "小");
            assert_eq!(step["remaining"], "he");
            assert_eq!(step["commit"], "");
        };
        select_small(&page);
        let (_, body) = request(
            address,
            &format!("/api/query?keys=he&scheme={scheme}&dict=fixtures&selected=%E5%B0%8F"),
            None,
        );
        let diagnostics: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(diagnostics["ranking"]["context_language"], "zh");
        assert_eq!(diagnostics["pinyin"]["paths"][0]["segmentation"], "he");

        assert_eq!(page.key("a")["remaining"], "hea");
        assert_eq!(page.key("Backspace")["remaining"], "he");
        let undo = page.key("Backspace");
        assert_eq!(undo["selected"], "");
        assert_eq!(undo["remaining"], original);

        assert_eq!(page.key("Escape")["remaining"], "");
        select_small(&page);
        assert_eq!(page.key("Enter")["commit"], "小he");
        select_small(&page);
        let cancelled = page.key("Escape");
        assert_eq!(cancelled["commit"], "");
        assert_eq!(cancelled["selected"], "");
        assert_eq!(cancelled["remaining"], "");

        for (language, text, expected) in [("ja", "へ", "小へ"), ("en", "he", "小he")] {
            select_small(&page);
            let forced = page.force(language);
            assert_eq!(page.select(&forced, text)["commit"], expected);
        }

        page.allow_learning = false;
        select_small(&page);
        let tail = page.post(json!({"action": "refresh"}));
        // Refresh restores the original keys after a partial conversion.
        assert_eq!(tail["selected"], "");
        assert_eq!(tail["remaining"], original);
        let tail = page.select(&tail, "小");
        assert_eq!(page.select(&tail, "和")["commit"], "小和");
        let next = page.type_keys(original);
        assert!(
            next["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["source"] != "UserDictionary")
        );
        page.key("Escape");

        page.allow_learning = true;
        let view = page.type_keys(original);
        let tail = page.select(&view, "小");
        let commit = page.select(&tail, "和");
        assert_eq!(commit["commit"], "小和");
        assert_eq!(commit["selected"], "");
        assert_eq!(commit["remaining"], "");
        let learned = page.type_keys(original);
        assert!(
            learned["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .take(3)
                .any(|row| row["text"] == "小和" && row["covered_keys"] == original.len()),
            "{scheme}: {learned}"
        );
        let prefix = page.select(&learned, "小");
        let suffix = prefix["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["language"] == "zh"
                    && row["covered_keys"] == 2
                    && !learned["candidates"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .take(3)
                        .any(|earlier| {
                            earlier["text"] == format!("小{}", row["text"].as_str().unwrap())
                        })
            })
            .unwrap()["text"]
            .as_str()
            .unwrap();
        let combined = format!("小{suffix}");
        assert_eq!(page.select(&prefix, suffix)["commit"], combined);
        let learned = page.type_keys(original);
        assert!(
            learned["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .take(3)
                .any(|row| row["text"] == combined),
            "{scheme}: {learned}"
        );
    }
}

#[test]
fn arrows_aliases_and_tab_move_the_shared_candidate_page() {
    let (_server, address) = start_server();
    let page = Typing::new(address, "paging");
    let first = page.type_keys("xian");
    assert_eq!(
        first["page"],
        json!({"index": 0, "has_previous": false, "has_next": true})
    );
    assert_eq!(page.key("ArrowLeft")["candidates"], first["candidates"]);
    let second = page.key("ArrowRight");
    assert_eq!(second["page"]["index"], 1);
    assert_eq!(second["remaining"], "xian");
    assert_ne!(first["candidates"], second["candidates"]);
    assert_eq!(page.key("-")["candidates"], first["candidates"]);
    assert_eq!(page.key("=")["candidates"], second["candidates"]);
    let tab = page.key("Tab");
    let forced = tab["forced_language"].as_str().unwrap();
    assert_eq!(tab["page"]["index"], 0);
    assert!(
        tab["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["language"] == forced)
    );
    assert!(page.key("n")["forced_language"].is_null());
    page.key("Escape");

    page.type_keys("xian");
    let second = page.key("PageDown");
    let row = &second["candidates"][0];
    let expected = row["text"].as_str().unwrap();
    let covered = row["covered_keys"].as_u64().unwrap() as usize;
    let picked = page.key("1");
    if covered == "xian".len() {
        assert_eq!(picked["commit"], expected);
        assert_eq!(picked["remaining"], "");
    } else {
        // Page 2 can start with a prefix such as 夏, which begins a partial selection.
        assert_eq!(picked["selected"], expected);
        assert_eq!(picked["remaining"], &"xian"[covered..]);
        page.key("Escape");
    }
    assert_eq!(page.key("ArrowRight")["handled"], false);

    let mut page = Typing::new(address, "scheme-keys");
    page.scheme = "weiruan";
    assert_eq!(page.type_keys("n;")["remaining"], "n;");
    page.key("Escape");
    assert_eq!(page.type_keys("konpyu-")["remaining"], "konpyu-");
    page.key("Escape");
    assert_eq!(page.type_keys("www.")["remaining"], "www.");
    assert_eq!(page.key("-")["remaining"], "www.-");
}

#[test]
fn sessions_keep_composition_and_punctuation_mode_per_page() {
    let (_server, address) = start_server();
    let mut first = Typing::new(address, "first");
    let second = Typing::new(address, "second");
    first.scheme = "xiaohe";
    let whole = first.type_keys("xnhe");
    assert_eq!(first.select(&whole, "小")["selected"], "小");
    assert_eq!(second.type_keys("made")["remaining"], "made");
    let toggled = first.post(json!({"action": "key", "key": ".", "modifiers": {"control": true}}));
    assert_eq!(toggled["punctuation_mode"], "always_fullwidth");
    assert_eq!(toggled["selected"], "小");
    assert_eq!(toggled["remaining"], "he");

    first.scheme = "quanpin";
    first.dict = "full";
    let refreshed = first.post(json!({"action": "refresh"}));
    assert_eq!(refreshed["selected"], "");
    assert_eq!(refreshed["remaining"], "xnhe");
    assert_eq!(refreshed["page"]["index"], 0);
    assert_eq!(refreshed["dictionary"]["requested"], "full");
    assert_eq!(refreshed["punctuation_mode"], "always_fullwidth");
    assert_eq!(first.post(json!({"action": "clear"}))["remaining"], "");

    let other = second.key("Enter");
    assert_eq!(other["commit"], "made");
    assert_eq!(other["punctuation_mode"], "follow_language");
    let invalid = json!({"id": "missing", "action": "select", "index": 0}).to_string();
    assert!(
        request(address, "/api/session", Some(&invalid))
            .0
            .starts_with("HTTP/1.1 409")
    );
    let invalid = json!({"id": "second", "action": "key", "key": "invalid"}).to_string();
    assert!(
        request(address, "/api/session", Some(&invalid))
            .0
            .starts_with("HTTP/1.1 400")
    );
}

#[test]
fn session_punctuates_with_context_and_reports_native_passthrough() {
    let (_server, address) = start_server();
    let mut page = Typing::new(address, "punctuation");
    for (before, expected) in [("我们", "，"), ("食べる", "，"), ("hello", "")] {
        page.context = before;
        let view = page.key(",");
        assert_eq!(view["commit"], expected);
        assert_eq!(view["handled"], !expected.is_empty());
    }
    page.context = "3";
    assert_eq!(page.key(".")["handled"], false);
    page.context = "你好";
    assert_eq!(page.key("\"")["commit"], "“");
    page.context = "你好“";
    assert_eq!(page.key("!")["commit"], "！");
    page.context = "你好“！";
    assert_eq!(page.key("\"")["commit"], "”");
    page.context = "";
    let view = page.type_keys("www.");
    assert_eq!(view["remaining"], "www.");
    assert_eq!(page.key("Enter")["commit"], "www.");
    page.type_keys("thank");
    assert_eq!(page.key(" ")["commit"], "thank");
    page.context = "thank";
    page.type_keys("you");
    let you = page.force("en");
    assert_eq!(page.select(&you, "you")["commit"], " you");
}
