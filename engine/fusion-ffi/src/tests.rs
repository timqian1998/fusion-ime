use super::*;
use fusion_core::dictionary::{Kind, format};
use std::{
    env,
    ffi::CStr,
    fmt::Write as _,
    fs,
    mem::MaybeUninit,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

mod composition_cache;
#[path = "../tests/c/fixture.rs"]
mod fixture;

fn utf8(text: &str) -> Utf8 {
    Utf8::view(text.as_bytes())
}

fn block(bytes: &[u8]) -> DictBytes {
    DictBytes {
        data: bytes.as_ptr(),
        len: bytes.len(),
    }
}

fn create() -> u64 {
    let mut handle = 0;
    // SAFETY: The settings and engine output are valid for this call.
    assert_eq!(
        unsafe { fusion_ime_engine_create(&AbiSettings::defaults(), &mut handle) },
        Status::Ok
    );
    assert_ne!(handle, 0);
    handle
}

fn query(engine: u64, keys: &str, limit: usize, force: u32) -> u64 {
    let mut result = 0;
    // SAFETY: All bytes and the output slot are valid through the call.
    assert_eq!(
        unsafe {
            fusion_ime_engine_query(
                engine,
                utf8(keys),
                utf8("我在"),
                Utf8::default(),
                limit,
                force,
                &mut result,
            )
        },
        Status::Ok
    );
    result
}

fn candidate(result: u64, list: u32, index: usize) -> CandidateView {
    let mut view = MaybeUninit::uninit();
    // SAFETY: The output is writable and the result stays live while the view is used.
    unsafe {
        assert_eq!(
            fusion_ime_result_candidate(result, list, index, view.as_mut_ptr()),
            Status::Ok
        );
        view.assume_init()
    }
}

fn count(result: u64, list: u32) -> usize {
    let mut count = 0;
    // SAFETY: The count output is writable.
    assert_eq!(
        unsafe { fusion_ime_result_count(result, list, &mut count) },
        Status::Ok
    );
    count
}

fn invalid_utf8() -> Utf8 {
    static BYTES: &[u8] = &[0xff];
    Utf8::view(BYTES)
}

struct FixtureDirectory(PathBuf);

impl FixtureDirectory {
    fn new() -> Self {
        // macOS clocks have microsecond resolution, so parallel tests need a counter.
        // `create_dir` fails on a collision instead of silently sharing a directory.
        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for _ in 0..8 {
            let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path =
                env::temp_dir().join(format!("fusion-ffi-词典-{}-{now}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    fixture::write(&path).unwrap();
                    return Self(path);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("failed to create {}: {error}", path.display()),
            }
        }
        panic!("no free fixture directory name");
    }
}

impl Drop for FixtureDirectory {
    fn drop(&mut self) {
        for kind in Kind::ALL {
            let _ = fs::remove_file(self.0.join(kind.file_name()));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

unsafe extern "C" {
    #[link_name = "fusion_ime_version"]
    fn version_from_c() -> *const c_char;
}

#[test]
fn header_and_rust_exports_match() {
    let header = include_str!("../include/fusion_ime.h");
    assert!(
        header
            .lines()
            .any(|line| line == "const char *fusion_ime_version(void);")
    );
    let mut prototypes: Vec<_> = header
        .lines()
        .filter(|line| line.ends_with(");"))
        .filter_map(|line| line.split_once('('))
        .filter_map(|(prefix, _)| prefix.split_whitespace().last())
        .filter_map(|name| name.trim_start_matches('*').strip_prefix("fusion_ime_"))
        .collect();
    let mut exports: Vec<_> = include_str!("lib.rs")
        .lines()
        .chain(include_str!("auxiliary.rs").lines())
        .chain(include_str!("session.rs").lines())
        .chain(include_str!("memory.rs").lines())
        .filter_map(|line| line.split_once("fn fusion_ime_"))
        .filter_map(|(_, suffix)| suffix.split_once('(').map(|(name, _)| name))
        .collect();
    exports.sort_unstable();
    prototypes.sort_unstable();
    assert_eq!(prototypes, exports);
    // SAFETY: The known export returns a static C string. The other output lives on the stack.
    unsafe {
        let legacy = version_from_c();
        assert!(!legacy.is_null());
        assert_eq!(CStr::from_ptr(legacy).to_bytes(), VERSION);
        let mut version = Utf8::default();
        assert_eq!(fusion_ime_version_utf8(&mut version), Status::Ok);
        assert_eq!(version.read().unwrap().as_bytes(), VERSION);
        assert_eq!(
            fusion_ime_version_utf8(ptr::null_mut()),
            Status::NullPointer
        );
    }
}

#[test]
fn prediction_handles_validate_inputs_and_snapshot_lifetimes() {
    let engine = create();
    let bytes = fixture::english_bigram();
    let mut result = 0;
    let mut query = AbiPredictionQuery {
        committed: utf8("thank"),
        context_before_cursor: Utf8::default(),
        limit: 5,
        language: 2,
        private_input: 0,
    };
    // SAFETY: The byte block and output slots stay alive for all uses.
    unsafe {
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, &block(&bytes), 1),
            Status::Ok
        );
        let mut settings = AbiSettings::defaults();
        settings.prediction_flags |= 1;
        assert_eq!(
            fusion_ime_engine_update_settings(engine, &settings),
            Status::Ok
        );
        assert_eq!(
            fusion_ime_engine_predict(engine, ptr::null(), &mut result),
            Status::NullPointer
        );
        query.language = 0;
        assert_eq!(
            fusion_ime_engine_predict(engine, &query, &mut result),
            Status::InvalidArgument
        );
        query.language = 2;
        query.private_input = 2;
        assert_eq!(
            fusion_ime_engine_predict(engine, &query, &mut result),
            Status::InvalidArgument
        );
        query.private_input = 0;
        query.committed = invalid_utf8();
        assert_eq!(
            fusion_ime_engine_predict(engine, &query, &mut result),
            Status::InvalidUtf8
        );
        query.committed = utf8("thank");
        assert_eq!(
            fusion_ime_engine_predict(engine, &query, &mut result),
            Status::Ok
        );
        let mut count = 0;
        assert_eq!(
            fusion_ime_result_count(result, 0, &mut count),
            Status::InvalidArgument
        );
        assert_eq!(fusion_ime_prediction_count(result, &mut count), Status::Ok);
        assert_eq!(count, 1);
        assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
        let mut view = MaybeUninit::uninit();
        assert_eq!(
            fusion_ime_prediction_candidate(result, 1, view.as_mut_ptr()),
            Status::OutOfRange
        );
        assert_eq!(
            fusion_ime_prediction_candidate(result, 0, view.as_mut_ptr()),
            Status::Ok
        );
        assert_eq!(view.assume_init().text.read().unwrap(), "you");
        assert_eq!(fusion_ime_result_release(result), Status::Ok);
        assert_eq!(
            fusion_ime_prediction_count(result, &mut count),
            Status::InvalidHandle
        );
    }
}

#[test]
fn settings_are_versioned_validated_and_copied() {
    let mut settings = MaybeUninit::uninit();
    let mut handle = 0;
    // SAFETY: Slots are correctly sized, and deliberately null inputs are checked by the ABI.
    unsafe {
        assert_eq!(
            fusion_ime_settings_default(0, settings.as_mut_ptr()),
            Status::AbiMismatch
        );
        assert_eq!(
            fusion_ime_settings_default(AbiSettings::SIZE, ptr::null_mut()),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_settings_default(AbiSettings::SIZE, settings.as_mut_ptr()),
            Status::Ok
        );
        let mut settings = settings.assume_init();
        assert_eq!(settings.struct_size, AbiSettings::SIZE);
        assert_eq!(settings.abi_version, 15);
        assert_eq!(
            AbiSettings::read(&settings).unwrap(),
            fusion_core::Settings::default()
        );
        assert_eq!(
            fusion_ime_engine_create(ptr::null(), &mut handle),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_engine_create(&settings, ptr::null_mut()),
            Status::NullPointer
        );
        settings.struct_size = 8;
        assert_eq!(
            fusion_ime_engine_create(&settings, &mut handle),
            Status::AbiMismatch
        );
        settings = AbiSettings::defaults();
        settings.abi_version = 1;
        assert_eq!(
            fusion_ime_engine_create(&settings, &mut handle),
            Status::AbiMismatch
        );
        settings = AbiSettings::defaults();
        settings.struct_size = std::mem::offset_of!(AbiSettings, punctuation_mode) as u32;
        assert_eq!(
            fusion_ime_engine_create(&settings, &mut handle),
            Status::AbiMismatch
        );
        settings = AbiSettings::defaults();
        settings.punctuation_mode = 3;
        assert_eq!(
            fusion_ime_engine_create(&settings, &mut handle),
            Status::InvalidArgument
        );

        #[repr(C)]
        struct Extended {
            prefix: AbiSettings,
            future: u64,
        }
        let mut extended = Extended {
            prefix: AbiSettings::defaults(),
            future: 123,
        };
        extended.prefix.struct_size = size_of::<Extended>() as u32;
        assert_eq!(
            fusion_ime_engine_create(&extended.prefix, &mut handle),
            Status::Ok
        );
        assert_eq!(
            fusion_ime_engine_update_settings(handle, ptr::null()),
            Status::NullPointer
        );
        let mut scheme = String::from("xiaohe");
        settings = AbiSettings::defaults();
        settings.input_mode = 1;
        settings.shuangpin_scheme = invalid_utf8();
        assert_eq!(
            fusion_ime_engine_update_settings(handle, &settings),
            Status::InvalidUtf8
        );
        settings.shuangpin_scheme = utf8("missing");
        assert_eq!(
            fusion_ime_engine_update_settings(handle, &settings),
            Status::InvalidArgument
        );
        settings.shuangpin_scheme = utf8(scheme.as_str());
        settings.languages = 1;
        settings.fuzzy_pairs = 1 | 1 << 18;
        settings.foreign_tie_break = 1;
        settings.pinyin_flags = 3;
        settings.auxiliary_guide = u32::from(b'a');
        assert_eq!(
            fusion_ime_engine_update_settings(handle, &settings),
            Status::InvalidArgument
        );
        settings.auxiliary_guide = u32::from(b'[');
        assert_eq!(
            fusion_ime_engine_update_settings(handle, &settings),
            Status::Ok
        );
        scheme.clear();
        with_engine(handle, |state| {
            let updated = state.engine.settings();
            assert_eq!(
                updated.input_mode,
                fusion_core::InputMode::Shuangpin {
                    scheme_id: "xiaohe".into()
                }
            );
            assert_eq!(
                updated.fuzzy_pairs,
                [fusion_core::FuzzyPair::ZZh, fusion_core::FuzzyPair::FuHu]
            );
            Ok(())
        })
        .unwrap();
        settings = AbiSettings::defaults();
        settings.languages = 8;
        assert_eq!(
            fusion_ime_engine_update_settings(handle, &settings),
            Status::InvalidArgument
        );
        let result = query(handle, "ka", 5, 0);
        assert_eq!(count(result, 2), 0);
        assert_eq!(count(result, 3), 0);
        assert_eq!(fusion_ime_result_release(result), Status::Ok);
        assert_eq!(fusion_ime_engine_destroy(handle), Status::Ok);
        assert_eq!(fusion_ime_engine_destroy(handle), Status::InvalidHandle);
        let next = create();
        assert_ne!(handle, next);
        assert_eq!(
            fusion_ime_engine_update_settings(handle, &AbiSettings::defaults()),
            Status::InvalidHandle
        );
        assert_eq!(fusion_ime_engine_destroy(next), Status::Ok);
    }
}

#[test]
fn paging_settings_require_the_abi_15_layout_and_ignore_legacy_extension_bytes() {
    let mut settings = AbiSettings::defaults();
    settings.paging_flags = u32::MAX;
    // SAFETY: All pointers refer to initialized settings and writable output.
    unsafe {
        let mut engine = 0;
        assert_eq!(
            fusion_ime_engine_create(&settings, &mut engine),
            Status::InvalidArgument
        );
        settings.struct_size = AbiSettings::LEGACY_SIZE;
        assert_eq!(
            fusion_ime_engine_create(&settings, &mut engine),
            Status::AbiMismatch
        );
        settings.struct_size = AbiSettings::SIZE;
        settings.abi_version = 14;
        assert_eq!(
            AbiSettings::read(&settings).unwrap().paging_keys,
            fusion_core::PagingKeys::default()
        );
    }
}

#[test]
fn punctuation_abi_validates_arguments_and_uses_engine_settings() {
    let engine = create();
    let mut out = MaybeUninit::uninit();
    let mut action = u32::MAX;
    let comma = u32::from(',');
    // SAFETY: Non-null inputs and outputs are live for each call.
    unsafe {
        assert_eq!(
            fusion_ime_engine_punctuate(
                engine,
                u32::from('['),
                utf8("カナ"),
                1,
                0,
                0,
                out.as_mut_ptr()
            ),
            Status::Ok
        );
        let result = out.assume_init_read();
        assert_eq!(result.language, 1);
        assert_eq!(&result.text[..result.text_len as usize], "【".as_bytes());
        assert_eq!(result.delete_before, 0);
        assert_eq!(
            fusion_ime_engine_punctuate(
                engine,
                comma,
                utf8("hello "),
                0,
                0,
                AUTOMATIC_SPACE,
                out.as_mut_ptr()
            ),
            Status::Ok
        );
        assert_eq!(out.assume_init_ref().delete_before, 1);
        assert_eq!(
            fusion_ime_engine_punctuate(
                engine,
                comma,
                Utf8::default(),
                3,
                0,
                NO_CONTEXT,
                ptr::null_mut()
            ),
            Status::NullPointer
        );
        let null_bytes = Utf8 {
            data: ptr::null(),
            len: 1,
        };
        assert_eq!(
            fusion_ime_engine_punctuate(engine, comma, null_bytes, 0, 0, 0, out.as_mut_ptr()),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_engine_punctuate(engine, comma, invalid_utf8(), 0, 0, 0, out.as_mut_ptr()),
            Status::InvalidUtf8
        );
        assert_eq!(
            fusion_ime_engine_punctuate(engine, 0xd800, Utf8::default(), 0, 0, 0, out.as_mut_ptr()),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_punctuate(engine, comma, Utf8::default(), 5, 0, 0, out.as_mut_ptr()),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_punctuate(
                engine,
                comma,
                utf8("x"),
                0,
                0,
                NO_CONTEXT,
                out.as_mut_ptr()
            ),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_composition_action(engine, u32::from('@'), utf8("name"), &mut action),
            Status::Ok
        );
        assert_eq!(action, 5);
        assert_eq!(
            fusion_ime_engine_composition_action(engine, comma, invalid_utf8(), &mut action),
            Status::InvalidUtf8
        );
        assert_eq!(
            fusion_ime_engine_composition_action(engine, comma, utf8("ni"), ptr::null_mut()),
            Status::NullPointer
        );
        let settings = AbiSettings {
            punctuation_mode: 1,
            ..AbiSettings::defaults()
        };
        assert_eq!(
            fusion_ime_engine_update_settings(engine, &settings),
            Status::Ok
        );
        assert_eq!(
            fusion_ime_engine_punctuate(engine, comma, utf8("カナ"), 0, 3, 0, out.as_mut_ptr()),
            Status::Ok
        );
        let result = out.assume_init_read();
        assert_eq!(
            (result.text[0], result.text_len, result.language),
            (b',', 1, 2)
        );
    }
    assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
}

#[test]
fn language_update_loads_new_dictionary_files_transactionally() {
    let directory = FixtureDirectory::new();
    let path = directory.0.to_str().unwrap();
    let japanese = directory.0.join(Kind::Japanese.file_name());
    fs::write(&japanese, b"invalid while disabled").unwrap();
    let mut settings = AbiSettings::defaults();
    settings.languages &= !4;
    let mut engine = 0;
    // SAFETY: Slots and UTF-8 are valid and the fixture files stay immutable while mapped.
    unsafe {
        assert_eq!(fusion_ime_engine_create(&settings, &mut engine), Status::Ok);
        assert_eq!(
            fusion_ime_engine_attach_directory(engine, utf8(path)),
            Status::Ok
        );
        let result = query(engine, "zhongguo", 9, 0);
        assert_eq!(count(result, 3), 0);
        assert_eq!(fusion_ime_result_release(result), Status::Ok);

        settings.languages |= 4;
        assert_eq!(
            fusion_ime_engine_update_settings(engine, &settings),
            Status::InvalidDictionary
        );
        let result = query(engine, "zhongguo", 9, 0);
        assert_eq!(count(result, 3), 0);
        assert_eq!(count(result, 1), 1);
        assert_eq!(fusion_ime_result_release(result), Status::Ok);

        fs::remove_file(&japanese).unwrap();
        fusion_cli::DictionaryPack::write_fixtures(&directory.0.join("full")).unwrap();
        fs::rename(
            directory.0.join("full").join(Kind::Japanese.file_name()),
            japanese,
        )
        .unwrap();
        assert_eq!(
            fusion_ime_engine_update_settings(engine, &settings),
            Status::Ok
        );
        let result = query(engine, "tsunami", 9, 0);
        assert!(count(result, 3) > 0);
        assert_eq!(fusion_ime_result_release(result), Status::Ok);
        assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
    }
}

#[test]
fn auxiliary_import_uses_directory_readings_with_japanese_disabled() {
    let directory = FixtureDirectory::new();
    let source = directory.0.join("synthetic-sound-shape.txt");
    let destination = directory.0.join("aux_xiaohe.tsv");
    let mandarin_path = directory.0.join(Kind::KanjiMandarin.file_name());
    // The Chinese fixture contains only the two-character word 中国.
    let reading = fusion_core::pinyin::SyllableId::from_spelling("yi").unwrap();
    let mut pool = 2u16.to_le_bytes().to_vec();
    pool.extend(reading.raw().to_le_bytes());
    let mut index = Vec::new();
    let mut rows = String::new();
    for character in ('一'..).take(2_000) {
        writeln!(rows, "{character}\tyijk").unwrap();
        index.extend(u32::try_from(pool.len()).unwrap().to_le_bytes());
        index.extend(0u32.to_le_bytes());
        pool.extend(3u16.to_le_bytes());
        pool.extend(character.encode_utf8(&mut [0; 4]).as_bytes());
    }
    let mandarin = format::encode(
        Kind::KanjiMandarin,
        0,
        [b"{}", &pool, &index, &[], &[], &[], &[]],
    )
    .unwrap();
    fs::write(&source, rows).unwrap();
    fs::write(&mandarin_path, &mandarin).unwrap();

    let japanese = 4;
    let mut settings = AbiSettings::defaults();
    settings.languages &= !japanese;
    let mut engine = 0;
    let import = |engine| {
        let mut report = MaybeUninit::<AuxImportView>::uninit();
        // SAFETY: The path bytes and output slot remain valid for the call.
        unsafe {
            assert_eq!(
                auxiliary::fusion_ime_engine_import_aux_report(
                    engine,
                    utf8(source.to_str().unwrap()),
                    utf8(destination.to_str().unwrap()),
                    report.as_mut_ptr(),
                ),
                Status::Ok
            );
            let report = report.assume_init();
            assert_eq!(
                report.format,
                fusion_core::auxiliary::Format::SoundShape as u32
            );
            (
                report.error,
                report.characters,
                report.phonetic_matches,
                report.phonetic_rows,
            )
        }
    };
    let chinese = fixture::chinese();
    let blocks = [block(&chinese), block(&mandarin)];
    let accepted = (0, 2_000, 2_000, 2_000);
    let rejected = (3, 0, 0, 2_000);
    // SAFETY: Output slots and inputs are valid; files and byte blocks remain
    // immutable while attached. The Mandarin file is only replaced while disabled.
    unsafe {
        assert_eq!(fusion_ime_engine_create(&settings, &mut engine), Status::Ok);
        assert_eq!(
            fusion_ime_engine_attach_directory(engine, utf8(directory.0.to_str().unwrap())),
            Status::Ok
        );
        assert_eq!(import(engine), accepted);
        let normalized = fs::read(&destination).unwrap();
        fs::remove_file(&mandarin_path).unwrap();
        assert_eq!(import(engine), rejected);
        assert_eq!(fs::read(&destination).unwrap(), normalized);
        fs::write(&mandarin_path, &mandarin).unwrap();

        settings.languages |= japanese;
        assert_eq!(
            fusion_ime_engine_update_settings(engine, &settings),
            Status::Ok
        );
        assert_eq!(import(engine), accepted);
        assert_eq!(fs::read(&destination).unwrap(), normalized);

        settings.languages &= !japanese;
        assert_eq!(
            fusion_ime_engine_update_settings(engine, &settings),
            Status::Ok
        );
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, blocks.as_ptr(), 1),
            Status::Ok
        );
        assert_eq!(import(engine), rejected);
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, blocks.as_ptr(), blocks.len()),
            Status::Ok
        );
        assert_eq!(import(engine), accepted);
        assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
    }
    fs::remove_file(source).unwrap();
    fs::remove_file(destination).unwrap();
}

#[test]
fn mounts_and_replaces_without_invalidating_owned_results() {
    let directory = FixtureDirectory::new();
    let path = directory.0.to_str().unwrap();
    let engine = create();
    let chinese = fixture::chinese();
    let english = fixture::english();
    let blocks = [block(&chinese), block(&english)];
    let mismatch = format::encode(
        Kind::ChineseBigram,
        0,
        [b"{}", &[], &[], &[], &[], &[], &[]],
    )
    .unwrap();
    let mut bad_header = chinese.clone();
    bad_header[0] ^= 1;
    let mut bad_word_offset = chinese.clone();
    let vocabulary = u32::from_le_bytes(bad_word_offset[72..76].try_into().unwrap()) as usize;
    bad_word_offset[vocabulary..vocabulary + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    // SAFETY: All buffers remain readable and immutable until they are detached.
    // Mapped fixture files are modified only after their maps have been released.
    unsafe {
        assert_eq!(
            fusion_ime_engine_attach_directory(engine, invalid_utf8()),
            Status::InvalidUtf8
        );
        assert_eq!(
            fusion_ime_engine_attach_directory(engine, utf8("")),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_attach_directory(
                engine,
                utf8(directory.0.join("missing").to_str().unwrap())
            ),
            Status::IoError
        );
        assert_eq!(
            fusion_ime_engine_attach_directory(engine, utf8(path)),
            Status::Ok
        );
        let mapped = query(engine, "zhongguo", 8, 0);
        let view = candidate(mapped, 1, 0);
        assert_eq!(view.text.read().unwrap(), "中国");
        assert_eq!(view.reading.read().unwrap(), "zhong guo");
        assert_eq!(view.language, 1);
        assert_eq!(view.source, 1);
        assert!(view.annotation.data.is_null());
        assert_eq!(view.annotation.len, 0);

        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, ptr::null(), 1),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_engine_attach_bytes(
                engine,
                &DictBytes {
                    data: ptr::null(),
                    len: 1
                },
                1
            ),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, &block(&bad_header), 1),
            Status::InvalidDictionary
        );
        let duplicate = [blocks[0]; 2];
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, duplicate.as_ptr(), duplicate.len()),
            Status::InvalidDictionary
        );
        let bad_pair = [blocks[0], block(&mismatch)];
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, bad_pair.as_ptr(), bad_pair.len()),
            Status::InvalidDictionary
        );
        let still_mapped = query(engine, "zhongguo", 8, 0);
        assert_eq!(count(still_mapped, 1), 1);
        assert_eq!(fusion_ime_result_release(still_mapped), Status::Ok);

        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, blocks.as_ptr(), blocks.len()),
            Status::Ok
        );
        fs::write(directory.0.join(Kind::Chinese.file_name()), &english).unwrap();
        assert_eq!(
            fusion_ime_engine_attach_directory(engine, utf8(path)),
            Status::InvalidDictionary
        );
        let from_bytes = query(engine, "zhongguo", 8, 0);
        assert_eq!(count(from_bytes, 1), 1);
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, &block(&bad_word_offset), 1),
            Status::Ok
        );
        let damaged_payload = query(engine, "zhongguo", 8, 0);
        assert_eq!(count(damaged_payload, 1), 0);
        assert_eq!(fusion_ime_result_release(damaged_payload), Status::Ok);
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, ptr::null(), 0),
            Status::Ok
        );
        let detached = query(engine, "zhongguo", 8, 0);
        assert_eq!(count(detached, 1), 0);
        assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
        assert_eq!(view.text.read().unwrap(), "中国");
        assert_eq!(candidate(from_bytes, 1, 0).text.read().unwrap(), "中国");
        for result in [mapped, from_bytes, detached] {
            assert_eq!(fusion_ime_result_release(result), Status::Ok);
            assert_eq!(fusion_ime_result_release(result), Status::InvalidHandle);
        }
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, ptr::null(), 0),
            Status::InvalidHandle
        );
    }
}

#[test]
fn exposes_all_lists_forced_language_and_owned_json() {
    let engine = create();
    let mut result = 0;
    let null_input = Utf8 {
        data: ptr::null(),
        len: 1,
    };
    // SAFETY: Writable output slots are independent; invalid inputs are checked before use.
    unsafe {
        assert_eq!(
            fusion_ime_engine_query(
                engine,
                utf8("ka"),
                Utf8::default(),
                Utf8::default(),
                5,
                0,
                ptr::null_mut()
            ),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_engine_query(
                engine,
                null_input,
                Utf8::default(),
                Utf8::default(),
                5,
                0,
                &mut result
            ),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_engine_query(
                engine,
                invalid_utf8(),
                Utf8::default(),
                Utf8::default(),
                5,
                0,
                &mut result
            ),
            Status::InvalidUtf8
        );
        assert_eq!(
            fusion_ime_engine_query(
                engine,
                utf8("ka"),
                invalid_utf8(),
                Utf8::default(),
                5,
                0,
                &mut result
            ),
            Status::InvalidUtf8
        );
        assert_eq!(
            fusion_ime_engine_query(
                engine,
                utf8("ka"),
                Utf8::default(),
                invalid_utf8(),
                5,
                0,
                &mut result
            ),
            Status::InvalidUtf8
        );
        assert_eq!(
            fusion_ime_engine_query(
                engine,
                utf8("ka"),
                Utf8::default(),
                Utf8::default(),
                5,
                4,
                &mut result
            ),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_query(
                0,
                utf8("ka"),
                Utf8::default(),
                Utf8::default(),
                5,
                0,
                &mut result
            ),
            Status::InvalidHandle
        );
        result = query(engine, "ka", 1, 3);
        assert_eq!(count(result, 0), 1);
        assert_eq!(count(result, 1), 0);
        assert_eq!(count(result, 2), 1);
        assert_eq!(count(result, 3), 1);
        assert_eq!(count(result, 4), 1);
        assert_eq!(candidate(result, 0, 0).language, 3);
        assert_eq!(candidate(result, 4, 0).source, 6);
        let mut length = 0;
        let mut slot = MaybeUninit::uninit();
        assert_eq!(
            fusion_ime_result_count(result, 9, &mut length),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_result_count(result, 0, ptr::null_mut()),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_result_candidate(result, 0, 1, slot.as_mut_ptr()),
            Status::OutOfRange
        );
        assert_eq!(
            fusion_ime_result_candidate(result, 0, 0, ptr::null_mut()),
            Status::NullPointer
        );

        let mut explanation = 0;
        let mut json = Utf8::default();
        assert_eq!(
            fusion_ime_result_explain(result, ptr::null_mut(), &mut json),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_result_explain(result, &mut explanation, ptr::null_mut()),
            Status::NullPointer
        );
        assert_eq!(
            fusion_ime_result_explain(result, &mut explanation, &mut json),
            Status::Ok
        );
        assert_eq!(fusion_ime_string_release(result), Status::InvalidHandle);
        assert_eq!(fusion_ime_result_release(result), Status::Ok);
        let explanation_json: serde_json::Value =
            serde_json::from_str(json.read().unwrap()).unwrap();
        assert_eq!(explanation_json["winner_reason"], "forced_language");
        assert_eq!(explanation_json["context_language"], "zh");
        assert_eq!(explanation_json["languages"].as_array().unwrap().len(), 3);
        assert_eq!(
            fusion_ime_result_explain(result, &mut explanation, &mut json),
            Status::InvalidHandle
        );
        assert_eq!(
            fusion_ime_result_count(result, 0, &mut length),
            Status::InvalidHandle
        );
        assert_eq!(
            fusion_ime_result_candidate(result, 0, 0, slot.as_mut_ptr()),
            Status::InvalidHandle
        );
        assert_eq!(fusion_ime_string_release(explanation), Status::Ok);
        assert_eq!(
            fusion_ime_string_release(explanation),
            Status::InvalidHandle
        );

        let raw = query(engine, "To\0kyō", 0, 0);
        assert_eq!(count(raw, 0), 0);
        assert_eq!(candidate(raw, 4, 0).text.read().unwrap(), "To\0kyō");
        assert_eq!(fusion_ime_result_release(raw), Status::Ok);
        let empty = query(engine, "", 8, 0);
        assert_eq!(count(empty, 4), 0);
        assert_eq!(fusion_ime_result_release(empty), Status::Ok);
        assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
    }
}

#[test]
fn feedback_checks_origin_index_and_learning_permission() {
    let engine = create();
    let other = create();
    let chinese = fixture::chinese();
    let english = fixture::english();
    let blocks = [block(&chinese), block(&english)];
    // SAFETY: Blocks outlive the attachment and the input/key views remain valid.
    unsafe {
        assert_eq!(
            fusion_ime_engine_attach_bytes(engine, blocks.as_ptr(), blocks.len()),
            Status::Ok
        );
        let result = query(engine, "zhongguo", 8, 0);
        assert_eq!(candidate(result, 0, 0).language, 1);
        let keys = utf8("zhongguo");
        assert_eq!(
            fusion_ime_engine_record_selection(other, result, 2, 0, keys, 1),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 2, 0, utf8("other"), 1),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 2, 0, invalid_utf8(), 1),
            Status::InvalidUtf8
        );
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 2, 0, keys, 2),
            Status::InvalidArgument
        );
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 2, 1, keys, 1),
            Status::OutOfRange
        );
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 2, 0, keys, 0),
            Status::Ok
        );
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 4, 0, keys, 1),
            Status::Ok
        );
        let unchanged = query(engine, "zhongguo", 8, 0);
        assert_eq!(candidate(unchanged, 0, 0).language, 1);
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 2, 0, keys, 1),
            Status::Ok
        );
        let learned = query(engine, "zhongguo", 8, 0);
        assert_eq!(candidate(learned, 0, 0).language, 2);
        assert_eq!(fusion_ime_result_release(result), Status::Ok);
        assert_eq!(
            fusion_ime_engine_record_selection(engine, result, 2, 0, keys, 1),
            Status::InvalidHandle
        );
        for result in [unchanged, learned] {
            assert_eq!(fusion_ime_result_release(result), Status::Ok);
        }
        assert_eq!(fusion_ime_engine_destroy(engine), Status::Ok);
        assert_eq!(fusion_ime_engine_destroy(other), Status::Ok);
    }
}

#[test]
fn catches_panics_and_represents_length_delimited_candidate_fields() {
    assert_eq!(
        guard(|| panic!("test panic in an ABI operation")),
        Status::Panic
    );
    let candidate = Candidate {
        text: "Arbeit".into(),
        language: Language::Other,
        reading: "あるばいと".into(),
        source: CandidateSource::Loanword,
        score: 0.0,
        covered_keys: 8,
        annotation: Some("〔德〕Arbeit".into()),
        alternate_origins: Vec::new(),
    };
    let view = CandidateView::from(&candidate);
    assert_eq!(view.source, 4);
    assert_eq!(view.language, 4);
    assert_eq!(view.covered_keys, 8);
    // SAFETY: The view still borrows the live candidate.
    assert_eq!(unsafe { view.annotation.read().unwrap() }, "〔德〕Arbeit");
}
