use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

const FIXTURE: &str = include_str!("../../../data/fixtures/eval_smoke.tsv");

struct TestHome(PathBuf);

impl TestHome {
    fn new() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let prefix = format!("fusion-eval-{}-{time}", std::process::id());
        Self::create(&env::temp_dir(), &prefix, &NEXT_ID)
    }

    fn create(parent: &Path, prefix: &str, next_id: &AtomicU64) -> Self {
        let mut retries = 7;
        loop {
            let id = next_id.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("{prefix}-{id}"));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists && retries > 0 => {
                    retries -= 1;
                }
                Err(error) => panic!("failed to create {}: {error}", path.display()),
            }
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fusion-cli"));
        command.env("FUSION_IME_HOME", &self.0);
        command
    }

    fn evaluate(&self, set: &Path, scheme: &str) -> PathBuf {
        let output = self
            .command()
            .args(["eval", "--set"])
            .arg(set)
            .args(["--scheme", scheme, "--dict", "fixtures"])
            .output()
            .unwrap();
        let stdout = success(output);
        let (_, directory) = stdout.trim_end().rsplit_once("Run directory: ").unwrap();
        directory.into()
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn read_run(directory: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(directory.join("run.json")).unwrap()).unwrap()
}

#[test]
fn foreign_context_examples_keep_chinese_visible_and_japanese_first() {
    let home = TestHome::new();
    let set = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/foreign_context.tsv");
    for scheme in ["quanpin", "xiaohe", "weiruan"] {
        let run = read_run(&home.evaluate(&set, scheme));
        assert_eq!(run["failures"], serde_json::json!([]), "{scheme}: {run}");
    }
}

#[test]
fn test_home_retries_when_directory_already_exists() {
    let root = TestHome::new();
    let existing = root.0.join("child-0");
    fs::create_dir(&existing).unwrap();
    let marker = existing.join("marker");
    fs::write(&marker, "existing").unwrap();

    let next_id = AtomicU64::new(0);
    let home = TestHome::create(&root.0, "child", &next_id);
    assert_eq!(home.0, root.0.join("child-1"));
    assert!(home.0.is_dir());
    assert_eq!(fs::read_to_string(marker).unwrap(), "existing");
}

#[test]
fn schemes_metrics_failure_and_diff() {
    let home = TestHome::new();
    let inputs = home.0.join("inputs");
    fs::create_dir(&inputs).unwrap();
    fs::write(inputs.join("sample.tsv"), FIXTURE).unwrap();
    let first = home.evaluate(&inputs, "quanpin");
    let run = read_run(&first);
    assert_eq!(run["sets"]["zh_words"]["cases"], 1);
    assert_eq!(run["sets"]["zh_words"]["top1"], 100.0);
    assert_eq!(run["sets"]["chinese"]["zh_interference"], 0.0);
    assert_eq!(run["sets"]["hard_b"]["language_accuracy"], 100.0);
    assert!(run["sets"]["overall"]["p95_ms"].as_f64().unwrap() > 0.0);
    assert!(first.join("summary.md").is_file());
    let xiaohe = home.evaluate(&inputs, "xiaohe");
    assert_eq!(read_run(&xiaohe)["sets"]["zh_sentences"], Value::Null);
    fs::write(
        inputs.join("sample.tsv"),
        FIXTURE.replace("中国", "测试反例"),
    )
    .unwrap();
    let second = home.evaluate(&inputs, "quanpin");
    let diff = success(
        home.command()
            .arg("eval-diff")
            .arg(&first)
            .arg(second.join("run.json"))
            .output()
            .unwrap(),
    );
    assert!(diff.lines().any(|line| line.starts_with("| zh_words |")
        && line.contains("-100.00 pp")
        && line.ends_with("| no |")));
}

#[test]
fn feedback_uses_recorded_settings_and_redacts_failed_inputs() {
    let home = TestHome::new();
    let input = home.0.join("feedback.tsv");
    let header = FIXTURE.lines().next().unwrap();
    let rows = [
        [
            "feedback",
            "1",
            "xiaohe",
            "ycj",
            "钥",
            "zh",
            "top1",
            "ranked",
            "z-zh",
            "1",
            "私有前文\\t\\n",
            "zh",
            "fixtures",
            "feedback:1",
            "[]",
        ],
        [
            "feedback",
            "2",
            "xiaohe",
            "Tokyo",
            "私有期望",
            "",
            "top1",
            "ranked",
            "",
            "0",
            "私有前文",
            "en",
            "none",
            "feedback:2",
            "[]",
        ],
    ];
    fs::write(
        &input,
        format!("{header}\n{}\n{}\n", rows[0].join("\t"), rows[1].join("\t")),
    )
    .unwrap();
    let run_dir = home.evaluate(&input, "xiaohe");
    let run = read_run(&run_dir);
    assert_eq!(run["settings_groups"], 2);
    assert_eq!(run["sets"]["feedback"]["cases"], 2);
    assert_eq!(run["sets"]["feedback"]["passed"], 1);
    assert_eq!(run["sets"]["feedback"]["language_cases"], 1);
    assert_eq!(
        run["failures"][0],
        serde_json::json!({"set": "feedback", "id": "2"})
    );
    for file in ["run.json", "summary.md"] {
        assert!(
            !fs::read_to_string(run_dir.join(file))
                .unwrap()
                .contains("私有")
        );
    }
}
