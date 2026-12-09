use super::*;
use crate::{memory::*, session::*};

const PREFIX: &str = "zhongguozhongguozhongguozhongguozhongguozhongguozhonggu";

fn check_next_key(with_shape: bool, before: impl Fn(u64), change: impl Fn(u64)) {
    let directory = FixtureDirectory::new();
    fusion_cli::DictionaryPack::write_fixtures(&directory.0).unwrap();
    let shape_prefix = format!("{}yc", "vsgo".repeat(12));
    let (prefix, next) = if with_shape {
        (shape_prefix.as_str(), 'j')
    } else {
        (PREFIX, 'o')
    };
    let settings = AbiSettings {
        pinyin_flags: AbiSettings::defaults().pinyin_flags | 2 | 8,
        input_mode: u32::from(with_shape),
        shuangpin_scheme: if with_shape {
            utf8("xiaohe")
        } else {
            Utf8::default()
        },
        ..AbiSettings::defaults()
    };
    let engines = [create(), create()];
    let mut sessions = [0; 2];
    // All ABI views are copied while the corresponding session is still live.
    unsafe {
        for (engine, session) in engines.into_iter().zip(&mut sessions) {
            assert_eq!(
                fusion_ime_engine_update_settings(engine, &settings),
                Status::Ok
            );
            assert_eq!(
                fusion_ime_engine_attach_directory(engine, utf8(directory.0.to_str().unwrap())),
                Status::Ok
            );
            before(engine);
            assert_eq!(fusion_ime_session_create(engine, session), Status::Ok);
            for ch in prefix.chars() {
                assert!(press(*session, ch).handled != 0);
            }
            change(engine);
        }
        with_engine(engines[1], |state| {
            state.engine.clear_composition_cache();
            Ok(())
        })
        .unwrap();
        let snapshots = sessions.map(|session| {
            let view = press(session, next);
            assert_eq!(view.remaining.read().unwrap(), format!("{prefix}{next}"));
            assert!(view.candidate_count > 0);
            let candidates = (0..view.candidate_count)
                .map(|index| {
                    let mut output = MaybeUninit::uninit();
                    assert_eq!(
                        fusion_ime_session_candidate(session, index, output.as_mut_ptr()),
                        Status::Ok
                    );
                    let entry = output.assume_init().candidate;
                    (
                        entry.text.read().unwrap().to_owned(),
                        entry.reading.read().unwrap().to_owned(),
                        entry.annotation.read().unwrap().to_owned(),
                        entry.covered_keys,
                        entry.source,
                        entry.language,
                    )
                })
                .collect::<Vec<_>>();
            if with_shape {
                assert!(candidates[0].0.ends_with('要'), "{candidates:?}");
            }
            (candidates, view.has_next)
        });
        assert_eq!(snapshots[0], snapshots[1]);
    }
    for (engine, session) in engines.into_iter().zip(sessions) {
        assert_eq!(fusion_ime_session_destroy(session), Status::Ok);
        assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
    }
}

fn press(session: u64, ch: char) -> SessionView {
    let event = KeyEvent {
        kind: 0,
        character: ch.into(),
        modifiers: 0,
    };
    let mut view = MaybeUninit::uninit();
    // The context is empty and the output slot is writable.
    unsafe {
        assert_eq!(
            fusion_ime_session_key(session, event, Utf8::default(), 1, view.as_mut_ptr()),
            Status::Ok
        );
        view.assume_init()
    }
}

fn shape_table(path: &std::path::Path) {
    let text = ('一'..).take(2_000).fold(String::new(), |mut text, ch| {
        writeln!(text, "{ch}\tss").unwrap();
        text
    });
    fs::write(path, text + "要\tjj\n").unwrap();
}

#[test]
fn next_key_after_load_aux() {
    let directory = FixtureDirectory::new();
    let table = directory.0.join("shape.tsv");
    shape_table(&table);
    check_next_key(
        true,
        |_| {},
        |engine| unsafe {
            assert_eq!(
                auxiliary::fusion_ime_engine_load_aux(engine, utf8(table.to_str().unwrap())),
                Status::Ok
            );
        },
    );
    fs::remove_file(table).unwrap();
}

#[test]
fn next_key_after_import_aux_report() {
    let directory = FixtureDirectory::new();
    let source = directory.0.join("input.tsv");
    let destination = directory.0.join("shape.tsv");
    shape_table(&source);
    check_next_key(
        true,
        |_| {},
        |engine| unsafe {
            let mut output = MaybeUninit::uninit();
            assert_eq!(
                auxiliary::fusion_ime_engine_import_aux_report(
                    engine,
                    utf8(source.to_str().unwrap()),
                    utf8(destination.to_str().unwrap()),
                    output.as_mut_ptr()
                ),
                Status::Ok
            );
            let report = output.assume_init();
            assert_eq!((report.error, report.characters), (0, 2_001));
        },
    );
    fs::remove_file(source).unwrap();
    fs::remove_file(destination).unwrap();
}

#[test]
fn next_key_after_clear_memory() {
    check_next_key(
        false,
        |engine| unsafe {
            let hit = query(engine, "zhongguo", 9, 1);
            assert_eq!(
                fusion_ime_engine_record_selection(engine, hit, 0, 0, utf8("zhongguo"), 1),
                Status::Ok
            );
            assert_eq!(fusion_ime_result_release(hit), Status::Ok);
        },
        |engine| {
            assert_eq!(fusion_ime_engine_clear_memory(engine), Status::Ok);
        },
    );
}

#[test]
fn next_key_after_import_memory_report() {
    let directory = FixtureDirectory::new();
    let path = directory.0.join("memory.tsv");
    fs::write(
        &path,
        concat!(
            "# fusion-ime-memory-tsv\t1\n",
            "kind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins\n",
            "word\t\"quanpin\"\t\"zhongguo\"\t\"中果\"\t\"zhong guo\"\t4\t4000000000\t\"zh\"\t\t\n",
        ),
    )
    .unwrap();
    check_next_key(
        false,
        |_| {},
        |engine| unsafe {
            let mut output = MaybeUninit::uninit();
            assert_eq!(
                fusion_ime_engine_import_memory_report(
                    engine,
                    utf8(path.to_str().unwrap()),
                    output.as_mut_ptr()
                ),
                Status::Ok
            );
            let report = output.assume_init();
            assert_eq!((report.error.code, report.added), (0, 1));
        },
    );
    fs::remove_file(path).unwrap();
}
