use std::{env, process::ExitCode};

mod auxiliary;
mod candidates;
mod eval;
mod latency;
mod memory;
mod memory_sync;
mod pinyin;
mod prediction;
mod punctuation;
mod romaji;
mod session;

const HELP: &str = concat!(
    "Fusion IME command-line test harness\n\n",
    "Usage: fusion-cli COMMAND [OPTIONS]\n\n",
    "Commands:\n",
    "  pinyin           Show pinyin segmentations\n",
    "  romaji           Show Japanese kana readings\n",
    "  punct            Explain punctuation and composition-key decisions\n",
    "  candidates       Show the three independent candidate lanes\n",
    "  predict          Show next-word predictions and their scores\n",
    "  session          Replay keystrokes through a shared input session\n",
    "  latency          Check per-keystroke latency with the full dictionaries\n",
    "  memory           Check typing heap usage with the full dictionaries\n",
    "  memory-sync      Reconcile learning records with a sync folder\n",
    "  build-dict       Compile the default dictionaries from TSV files\n",
    "  web-dict         Derive compact browser dictionaries from a full pack\n",
    "  verify-dict      Verify complete dictionary file checksums\n",
    "  import-aux       Import a local Xiaohe shape table\n",
    "  eval             Run a keystroke evaluation and save metrics\n",
    "  eval-learning    Measure repeated typing and learning transfer\n",
    "  eval-diff        Compare two evaluation runs\n\n",
    "Options:\n",
    "  -h, --help       Print help\n",
    "  -V, --version    Print version",
);

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let option = args.next().unwrap_or_else(|| "--help".into());

    let command = match option.to_str() {
        Some("pinyin") => Some(pinyin::run(args.by_ref())),
        Some("romaji") => Some(romaji::run(args.by_ref())),
        Some("punct") => Some(punctuation::run(args.by_ref())),
        Some("build-dict") => Some(fusion_cli::build_dict(args.by_ref())),
        Some("web-dict") => Some(fusion_cli::web_dict(args.by_ref())),
        Some("verify-dict") => Some(fusion_cli::verify_dict(args.by_ref())),
        Some("import-aux") => Some(auxiliary::run(args.by_ref())),
        Some("candidates") => Some(candidates::run(args.by_ref())),
        Some("predict") => Some(prediction::run(args.by_ref())),
        Some("session") => Some(session::run(args.by_ref())),
        Some("latency") => Some(latency::run(args.by_ref())),
        Some("memory") => Some(memory::run(args.by_ref())),
        Some("memory-sync") => Some(memory_sync::run(args.by_ref())),
        Some("eval") => Some(eval::run(args.by_ref())),
        Some("eval-learning") => Some(eval::learning::run(args.by_ref())),
        Some("eval-diff") => Some(eval::diff(args.by_ref())),
        _ => None,
    };
    if let Some(result) = command {
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!(
                    "{error}. Run fusion-cli {} --help for usage.",
                    option.to_string_lossy()
                );
                ExitCode::from(2)
            }
        };
    }

    if args.next().is_none() {
        if option == "--help" || option == "-h" {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        if option == "--version" || option == "-V" {
            println!("fusion-cli {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
    }

    eprintln!("Invalid arguments. Run fusion-cli --help for usage.");
    ExitCode::from(2)
}
