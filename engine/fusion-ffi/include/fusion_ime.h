#ifndef FUSION_IME_H
#define FUSION_IME_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef int32_t fusion_ime_status;
#define FUSION_IME_OK 0
#define FUSION_IME_NULL_POINTER 1
#define FUSION_IME_INVALID_ARGUMENT 2
#define FUSION_IME_INVALID_UTF8 3
#define FUSION_IME_ABI_MISMATCH 4
#define FUSION_IME_INVALID_HANDLE 5
#define FUSION_IME_IO_ERROR 6
#define FUSION_IME_INVALID_DICTIONARY 7
#define FUSION_IME_OUT_OF_RANGE 8
#define FUSION_IME_PANIC 9
#define FUSION_IME_INTERNAL_ERROR 10

/* Opaque tokens. Zero is invalid. Release each token once with its matching
 * function in the same loaded library. Stale tokens cannot be reused.
 * Serialize all calls on each engine (including destruction and selection).
 * Different engines can be used concurrently. Result reads may be concurrent;
 * finish all uses of results, strings and their views before releasing them.
 *
 * All input pointers must address valid, initialized storage for the length
 * read. Output pointers must be aligned, writable and separate from inputs.
 * Inputs are borrowed just for the call, except attached dictionary bytes.
 * Treat status outputs as valid only on success.
 */
typedef uint64_t fusion_ime_engine;
typedef uint64_t fusion_ime_result;
typedef uint64_t fusion_ime_string;
typedef uint64_t fusion_ime_session;

/* UTF-8 byte count, with no required NUL terminator. {NULL, 0} is empty.
 * Output views are read-only and must never be freed directly.
 */
typedef struct {
    const uint8_t *data;
    size_t len;
} fusion_ime_utf8;

typedef struct {
    const uint8_t *data;
    size_t len;
} fusion_ime_dict_bytes;

typedef uint32_t fusion_ime_language;
#define FUSION_IME_LANGUAGE_AUTO 0
#define FUSION_IME_LANGUAGE_CHINESE 1
#define FUSION_IME_LANGUAGE_ENGLISH 2
#define FUSION_IME_LANGUAGE_JAPANESE 3
#define FUSION_IME_LANGUAGE_OTHER 4

typedef uint32_t fusion_ime_list;
#define FUSION_IME_LIST_FINAL 0
#define FUSION_IME_LIST_CHINESE 1
#define FUSION_IME_LIST_ENGLISH 2
#define FUSION_IME_LIST_JAPANESE 3
#define FUSION_IME_LIST_RAW 4

typedef uint32_t fusion_ime_source;
#define FUSION_IME_SOURCE_DICTIONARY 1
#define FUSION_IME_SOURCE_USER_DICTIONARY 2
#define FUSION_IME_SOURCE_MIXED_READING 3
#define FUSION_IME_SOURCE_LOANWORD 4
#define FUSION_IME_SOURCE_KANA 5
#define FUSION_IME_SOURCE_RAW_INPUT 6
#define FUSION_IME_SOURCE_DICTIONARY_PREFIX 7
#define FUSION_IME_SOURCE_PINYIN_ONLY 8
#define FUSION_IME_SOURCE_LOANWORD_BY_ORIGINAL 9
#define FUSION_IME_SOURCE_LONG_WORD_PREDICTION 10
#define FUSION_IME_SOURCE_AUTOCORRECT 11
#define FUSION_IME_SOURCE_ABBREVIATION 12
#define FUSION_IME_SOURCE_AFTER_COMMIT_PREDICTION 13

#define FUSION_IME_ABI_VERSION 15
#define FUSION_IME_INPUT_FULL_PINYIN 0
#define FUSION_IME_INPUT_SHUANGPIN 1
#define FUSION_IME_ENABLE_CHINESE (UINT32_C(1) << 0) /* Compatibility bit; Chinese is always on. */
#define FUSION_IME_ENABLE_ENGLISH (UINT32_C(1) << 1)
#define FUSION_IME_ENABLE_JAPANESE (UINT32_C(1) << 2)
#define FUSION_IME_EXPAND_RETROFLEX_INITIALS (UINT32_C(1) << 0)
#define FUSION_IME_ENABLE_AUXILIARY (UINT32_C(1) << 1)
#define FUSION_IME_ENABLE_AUTOCORRECT (UINT32_C(1) << 2)
#define FUSION_IME_AUXILIARY_XIAOHE (UINT32_C(1) << 3) /* With ENABLE_AUXILIARY; clear for radical. */
#define FUSION_IME_SHOW_SHAPE_CODES (UINT32_C(1) << 4) /* ABI 13; applies with ENABLE_AUXILIARY. */
#define FUSION_IME_SHAPE_NOTE_MAX_BYTES 8 /* Three two-letter codes and two slashes. */
#define FUSION_IME_TIE_JAPANESE_FIRST 0
#define FUSION_IME_TIE_ENGLISH_FIRST 1
#define FUSION_IME_PUNCT_FOLLOW_LANGUAGE 0
#define FUSION_IME_PUNCT_ALWAYS_HALFWIDTH 1
#define FUSION_IME_PUNCT_ALWAYS_FULLWIDTH 2
#define FUSION_IME_PREDICT_AFTER_COMMIT (UINT32_C(1) << 0)
#define FUSION_IME_PREDICT_LONG_WORD (UINT32_C(1) << 1)
#define FUSION_IME_PAGING_ARROWS (UINT32_C(1) << 0)
#define FUSION_IME_PAGING_MINUS_EQUAL (UINT32_C(1) << 1)
#define FUSION_IME_PAGING_BRACKETS (UINT32_C(1) << 2) /* '<' and '>'. */

#define FUSION_IME_FUZZY_Z_ZH (UINT32_C(1) << 0)
#define FUSION_IME_FUZZY_C_CH (UINT32_C(1) << 1)
#define FUSION_IME_FUZZY_S_SH (UINT32_C(1) << 2)
#define FUSION_IME_FUZZY_N_L (UINT32_C(1) << 3)
#define FUSION_IME_FUZZY_H_F (UINT32_C(1) << 4)
#define FUSION_IME_FUZZY_R_L (UINT32_C(1) << 5)
#define FUSION_IME_FUZZY_AN_ANG (UINT32_C(1) << 6)
#define FUSION_IME_FUZZY_EN_ENG (UINT32_C(1) << 7)
#define FUSION_IME_FUZZY_IN_ING (UINT32_C(1) << 8)
#define FUSION_IME_FUZZY_IAN_IANG (UINT32_C(1) << 9)
#define FUSION_IME_FUZZY_UAN_UANG (UINT32_C(1) << 10)
#define FUSION_IME_FUZZY_FA_HUA (UINT32_C(1) << 11)
#define FUSION_IME_FUZZY_FAN_HUAN (UINT32_C(1) << 12)
#define FUSION_IME_FUZZY_FANG_HUANG (UINT32_C(1) << 13)
#define FUSION_IME_FUZZY_FEI_HUI (UINT32_C(1) << 14)
#define FUSION_IME_FUZZY_FEN_HUN (UINT32_C(1) << 15)
#define FUSION_IME_FUZZY_FENG_HONG (UINT32_C(1) << 16)
#define FUSION_IME_FUZZY_FO_HUO (UINT32_C(1) << 17)
#define FUSION_IME_FUZZY_FU_HU (UINT32_C(1) << 18)

typedef struct {
    uint32_t struct_size; /* Bytes supplied by the caller. */
    uint32_t abi_version;
    uint32_t input_mode;
    uint32_t languages; /* FUSION_IME_ENABLE_ENGLISH and FUSION_IME_ENABLE_JAPANESE default on. */
    uint32_t fuzzy_pairs; /* FUSION_IME_FUZZY_* mask. */
    uint32_t pinyin_flags;
    uint32_t auxiliary_guide; /* ASCII key, default '['. */
    uint32_t foreign_tie_break;
    fusion_ime_utf8 shuangpin_scheme; /* Empty for full pinyin. Copied by the library. */
    uint32_t punctuation_mode; /* FUSION_IME_PUNCT_FOLLOW_LANGUAGE by default. */
    uint32_t prediction_flags; /* Defaults to FUSION_IME_PREDICT_LONG_WORD. */
    uint32_t long_word_min_frequency_ppb; /* Parts per billion, default 2000. */
    size_t candidate_size; /* Initialized by fusion_ime_settings_default. */
    uint32_t paging_flags; /* ABI 15. Defaults to ARROWS | BRACKETS. */
} fusion_ime_settings;

typedef uint32_t fusion_ime_aux_source;
#define FUSION_IME_AUX_OFF 0
#define FUSION_IME_AUX_RADICAL 1
#define FUSION_IME_AUX_XIAOHE 2
#define FUSION_IME_AUX_RADICAL_FALLBACK 3

#define FUSION_IME_AUX_FORMAT_UNKNOWN 0
#define FUSION_IME_AUX_FORMAT_TWO_COLUMN 1
#define FUSION_IME_AUX_FORMAT_SOUND_SHAPE 2
#define FUSION_IME_AUX_FORMAT_RIME 3
#define FUSION_IME_AUX_IMPORT_OK 0
#define FUSION_IME_AUX_IMPORT_READ 1
#define FUSION_IME_AUX_IMPORT_ENCODING 2
#define FUSION_IME_AUX_IMPORT_NOT_XIAOHE 3
#define FUSION_IME_AUX_IMPORT_WRITE 4

typedef struct {
    uint32_t format;
    uint32_t error;
    size_t characters;
    size_t ignored;
    size_t malformed;
    size_t multi_character;
    size_t reading_mismatch;
    size_t phonetic_rows;
    size_t phonetic_matches;
    size_t first_line; /* One-based, zero when no bad row was found. */
    size_t first_summary_len;
    uint8_t first_summary[320]; /* Inline UTF-8, read exactly first_summary_len bytes. */
} fusion_ime_aux_import_report;

#define FUSION_IME_PUNCT_NO_CONTEXT (UINT32_C(1) << 0)
#define FUSION_IME_PUNCT_AUTOMATIC_SPACE (UINT32_C(1) << 1)
#define FUSION_IME_PUNCT_DOUBLE_QUOTE_OPEN (UINT32_C(1) << 2)
#define FUSION_IME_PUNCT_SINGLE_QUOTE_OPEN (UINT32_C(1) << 3)

typedef struct {
    uint8_t text[8]; /* Inline UTF-8. Read exactly text_len bytes. */
    uint32_t text_len;
    uint32_t delete_before; /* Unicode scalar values immediately before the cursor. */
    fusion_ime_language language;
    uint32_t next_quote_flags; /* Save the two quote bits after a successful commit. */
} fusion_ime_punctuation;

typedef uint32_t fusion_ime_composition_action;
#define FUSION_IME_ACTION_PUNCTUATION 0
#define FUSION_IME_ACTION_SCHEME_KEY 1
#define FUSION_IME_ACTION_PINYIN_SEPARATOR 2
#define FUSION_IME_ACTION_AUXILIARY_GUIDE 3
#define FUSION_IME_ACTION_ROMAJI_LONG_VOWEL 4
#define FUSION_IME_ACTION_VERBATIM 5
#define FUSION_IME_ACTION_CANDIDATE_SELECTION 6

typedef struct {
    fusion_ime_utf8 text;
    fusion_ime_utf8 reading;
    fusion_ime_utf8 annotation; /* {NULL, 0} if absent. */
    fusion_ime_language language;
    fusion_ime_source source;
    size_t covered_keys; /* Exclusive end of the consumed key prefix, in UTF-8 bytes. */
} fusion_ime_candidate;

typedef struct {
    fusion_ime_utf8 committed;
    fusion_ime_utf8 context_before_cursor; /* Before or including the commit. */
    size_t limit;
    fusion_ime_language language; /* CHINESE, ENGLISH or JAPANESE. */
    uint8_t private_input; /* 1 in password or other private fields, 0 otherwise. */
} fusion_ime_prediction_query;

typedef struct {
    fusion_ime_utf8 text;
    fusion_ime_language language;
    uint32_t corpus_count;
    float bigram_probability;
    float memory_boost;
    float score; /* bigram_probability + memory_boost */
} fusion_ime_prediction;

/* Legacy version symbol. The view is static and additionally NUL-terminated.
 * Returns NULL if a panic was caught. Prefer fusion_ime_version_utf8.
 */
const char *fusion_ime_version(void);
/* The returned bytes remain valid until the library is unloaded. */
fusion_ime_status fusion_ime_version_utf8(fusion_ime_utf8 *out);

/* Pass sizeof(*out) as out_size. A buffer with the ABI 6–14 layout receives
 * ABI 14 defaults. ABI 6–14 input settings use the default paging keys.
 * Settings from ABI versions 1 through 5 are rejected.
 */
fusion_ime_status fusion_ime_settings_default(uint32_t out_size, fusion_ime_settings *out);
fusion_ime_status fusion_ime_engine_create(const fusion_ime_settings *settings, fusion_ime_engine *out);
fusion_ime_status fusion_ime_engine_destroy(fusion_ime_engine engine);
/* Language changes add and remove mappings from an attached directory.
 * On failure, settings and dictionaries are preserved. Call session_refresh
 * to redraw any active composition with the new settings.
 */
fusion_ime_status fusion_ime_engine_update_settings(fusion_ime_engine engine, const fusion_ime_settings *settings);

/* ABI 13. Paths are caller-supplied UTF-8. Inspect report.error for validation and I/O failures.
 * Success atomically replaces destination and loads it. A failed import retains the active table.
 * For phonetic validation, a directory attachment allows temporarily reading
 * ja_kanji_mandarin.dict when the Mandarin readings are not attached, even with Japanese disabled.
 * With attach_bytes, only attached dictionaries are used. Include the Mandarin readings block
 * alongside the Chinese dictionary to make both reading sources available. */
fusion_ime_status fusion_ime_engine_import_aux_report(fusion_ime_engine engine, fusion_ime_utf8 source, fusion_ime_utf8 destination, fusion_ime_aux_import_report *out);
/* An empty path unloads the table. A failed load also falls back to radical if Xiaohe is selected. */
fusion_ime_status fusion_ime_engine_load_aux(fusion_ime_engine engine, fusion_ime_utf8 path);
fusion_ime_status fusion_ime_engine_aux_source(fusion_ime_engine engine, fusion_ime_aux_source *out);

/* key is a Unicode scalar value. Set NO_CONTEXT with empty before if the
 * application cannot read it. Empty before with no flag means a readable
 * empty prefix. last_language is the last IME commit (AUTO if absent).
 * candidate_language is AUTO unless punctuation follows a candidate commit
 * for the same key. Pass before without that candidate. FollowLanguage uses
 * the sentence at the cursor, including the candidate when provided. Chinese
 * and Japanese sentences use Chinese punctuation. English sentences use
 * halfwidth punctuation. Digits do not affect the language.
 * Set AUTOMATIC_SPACE only if the space is still immediately before the cursor.
 */
fusion_ime_status fusion_ime_engine_punctuate(fusion_ime_engine engine, uint32_t key, fusion_ime_utf8 before, fusion_ime_language last_language, fusion_ime_language candidate_language, uint32_t flags, fusion_ime_punctuation *out);
/* Call before appending a punctuation or number key. Append for SCHEME_KEY,
 * PINYIN_SEPARATOR, AUXILIARY_GUIDE, ROMAJI_LONG_VOWEL and VERBATIM.
 * For PUNCTUATION, commit the first candidate if present and pass its
 * language to punctuate. CANDIDATE_SELECTION remains a shell action.
 */
fusion_ime_status fusion_ime_engine_composition_action(fusion_ime_engine engine, uint32_t key, fusion_ime_utf8 keys, fusion_ime_composition_action *out);

/* Replace all attached dictionaries after validation. The directory must
 * contain at least one dictionary under its standard .dict filename. Files
 * may be omitted. Only files for enabled languages are opened. The library
 * retains the directory for future settings changes and owns the read-only mappings. While mapped,
 * files must remain immutable (publish updates by replacing files).
 */
fusion_ime_status fusion_ime_engine_attach_directory(fusion_ime_engine engine, fusion_ime_utf8 directory);
/* Each block is one complete dictionary file. The library does not copy it.
 * On success, retain its bytes unchanged until the next successful attach
 * or engine destruction. On failure the previous dictionaries stay attached.
 * The descriptor array is used only for the call. {NULL, count=0} detaches all.
 */
fusion_ime_status fusion_ime_engine_attach_bytes(fusion_ime_engine engine, const fusion_ime_dict_bytes *blocks, size_t count);

/* Limit applies separately to the final list and each language lane. RAW has
 * one verbatim candidate if keys is nonempty, even at limit zero. Forced
 * language accepts AUTO (0), CHINESE, ENGLISH or JAPANESE.
 * Results own their data and can outlive the engine or its attached files.
 * Pass only the unselected keys. selected_prefix is the selected text following
 * context_before_cursor in the same composition, or {NULL, 0} to start one.
 */
fusion_ime_status fusion_ime_engine_query(fusion_ime_engine engine, fusion_ime_utf8 keys, fusion_ime_utf8 context_before_cursor, fusion_ime_utf8 selected_prefix, size_t limit, fusion_ime_language forced_language, fusion_ime_result *out);
fusion_ime_status fusion_ime_result_count(fusion_ime_result result, fusion_ime_list list, size_t *out);
/* The candidate views stay valid until result release. Index is zero-based. */
fusion_ime_status fusion_ime_result_candidate(fusion_ime_result result, fusion_ime_list list, size_t index, fusion_ime_candidate *out);
fusion_ime_status fusion_ime_result_release(fusion_ime_result result);

/* Call after committing, with the creating engine, result and original keys.
 * Pass 0 to suppress learning or 1 to allow it. Only whole-key candidate
 * selections are learned by this function.
 */
fusion_ime_status fusion_ime_engine_record_selection(fusion_ime_engine engine, fusion_ime_result result, fusion_ime_list list, size_t index, fusion_ime_utf8 keys, uint8_t allow_learning);

/* ABI 10. Attach a local ranking-memory file, replacing the current view with
 * its contents. A missing file is created on the first write. An empty path
 * detaches the file and retains the current view in memory. */
fusion_ime_status fusion_ime_engine_set_memory_file(fusion_ime_engine engine, fusion_ime_utf8 path);
/* Pass 0 or 1. Incognito still reads learned rankings. Learning is skipped,
 * and export, import, delete and clear return FUSION_IME_IO_ERROR. */
fusion_ime_status fusion_ime_engine_set_incognito(fusion_ime_engine engine, uint8_t enabled);
/* Use a composition query result and the original query keys. Partial
 * candidates forget the covered prefix. Base dictionary entries stay visible. */
fusion_ime_status fusion_ime_engine_delete_learning(fusion_ime_engine engine, fusion_ime_result result, fusion_ime_list list, size_t index, fusion_ime_utf8 keys);
fusion_ime_status fusion_ime_engine_export_memory(fusion_ime_engine engine, fusion_ime_utf8 path);
fusion_ime_status fusion_ime_engine_import_memory(fusion_ime_engine engine, fusion_ime_utf8 path);
fusion_ime_status fusion_ime_engine_clear_memory(fusion_ime_engine engine);

/* ABI 11. Operation results use their own stable error codes. */
typedef uint32_t fusion_ime_memory_error_code;
#define FUSION_IME_MEMORY_NONE 0
#define FUSION_IME_MEMORY_NOT_FOUND 1
#define FUSION_IME_MEMORY_PERMISSION_DENIED 2
#define FUSION_IME_MEMORY_INVALID_HEADER 3
#define FUSION_IME_MEMORY_INVALID_ROW 4
#define FUSION_IME_MEMORY_LIMIT_EXCEEDED 5
#define FUSION_IME_MEMORY_INCOGNITO 6
#define FUSION_IME_MEMORY_INVALID_PATH 7
#define FUSION_IME_MEMORY_LOCK_TIMEOUT 8
#define FUSION_IME_MEMORY_STORAGE_FULL 9
#define FUSION_IME_MEMORY_FILE_BUSY 10
#define FUSION_IME_MEMORY_INVALID_JOURNAL 11
#define FUSION_IME_MEMORY_IO 12

typedef struct {
    fusion_ime_memory_error_code code;
    uint32_t line; /* One-based physical TSV line, or 0 if unavailable. */
    fusion_ime_utf8 message; /* Static English UTF-8, valid while the library is loaded. */
} fusion_ime_memory_issue;

typedef struct {
    uint32_t added;
    uint32_t merged;
    uint32_t skipped;
    fusion_ime_memory_issue first_issue;
    fusion_ime_memory_issue error; /* Fatal error, or NONE after a successful import. */
} fusion_ime_memory_import_report;

typedef struct {
    uint32_t written;
    fusion_ime_memory_issue error;
} fusion_ime_memory_export_report;

typedef struct {
    uint64_t entries; /* Selection, app, user-word and pending-word records in memory. */
    uint64_t unix_milliseconds; /* Time of last error, or 0. */
    fusion_ime_memory_issue last_error;
    uint32_t consecutive_failures;
    uint8_t file_attached;
    uint8_t incognito;
} fusion_ime_memory_status;

/* FUSION_IME_OK means the output was filled. Check its error code separately.
 * Report import accepts valid rows alongside bad rows, unlike the strict ABI 10 function.
 * Blank lines do not count. Skips include malformed or already-current records.
 * A fatal error commits no imported records and returns zero added/merged counts.
 * Export reports the number of data rows published, or zero on failure.
 */
fusion_ime_status fusion_ime_engine_import_memory_report(fusion_ime_engine engine, fusion_ime_utf8 path, fusion_ime_memory_import_report *out);
fusion_ime_status fusion_ime_engine_export_memory_report(fusion_ime_engine engine, fusion_ime_utf8 path, fusion_ime_memory_export_report *out);
/* Snapshot only. The last error describes the attached journal, not TSV parsing. */
fusion_ime_status fusion_ime_engine_memory_status(fusion_ime_engine engine, fusion_ime_memory_status *out);
/* Retry immediately. Check out->code after FUSION_IME_OK. */
fusion_ime_status fusion_ime_engine_retry_memory(fusion_ime_engine engine, fusion_ime_memory_issue *out);

/* ABI 12. Run due persistence work between edits, e.g. from an idle timer.
 * Writes 1 only when a compacted snapshot is published. A detached journal,
 * incognito mode, or a concurrent change can leave *out at 0. */
fusion_ime_status fusion_ime_engine_maintain_memory(fusion_ime_engine engine, uint8_t *out);

/* ABI 14. Status codes for folder sync. */
enum {
    FUSION_IME_SYNC_NONE = 0,
    FUSION_IME_SYNC_MEMORY_FILE_REQUIRED = 1,
    FUSION_IME_SYNC_UNAVAILABLE = 2,
    FUSION_IME_SYNC_PERMISSION_DENIED = 3,
    FUSION_IME_SYNC_PLACEHOLDER = 4,
    FUSION_IME_SYNC_INVALID_SNAPSHOT = 5,
    FUSION_IME_SYNC_LIMIT_EXCEEDED = 6,
    FUSION_IME_SYNC_BUSY = 7,
    FUSION_IME_SYNC_IO = 8
};
typedef struct {
    uint64_t last_success_unix_ms; /* 0 before the first complete success. */
    uint32_t devices;             /* Other devices with valid snapshots. */
    uint32_t last_error;          /* FUSION_IME_SYNC_* */
    uint8_t enabled;
    uint8_t publishing_paused;
} fusion_ime_sync_status;

/* Attach a local memory file first. An empty path disables sync.
 * Set and sync_now perform I/O, so call from outside key handling.
 * FUSION_IME_OK means the output was filled. Inspect last_error separately.
 * Subsequent automatic attempts run from maintain_memory. */
fusion_ime_status fusion_ime_engine_set_sync_folder(fusion_ime_engine engine, fusion_ime_utf8 path, fusion_ime_sync_status *out);
fusion_ime_status fusion_ime_engine_sync_now(fusion_ime_engine engine, fusion_ime_sync_status *out);
fusion_ime_status fusion_ime_engine_sync_status(fusion_ime_engine engine, fusion_ime_sync_status *out);
/* Pause publishing and remove this device's file. Setting a folder resumes publishing. */
fusion_ime_status fusion_ime_engine_delete_sync_file(fusion_ime_engine engine);

/* Serializes the explanation from the result into an independent string.
 * The JSON view stays valid until the returned string handle is released.
 */
fusion_ime_status fusion_ime_result_explain(fusion_ime_result result, fusion_ime_string *out_string, fusion_ime_utf8 *out_json);
fusion_ime_status fusion_ime_string_release(fusion_ime_string string);

/* Query immediately after a commit by this IME. Private input and a disabled
 * switch return an empty result. Release results with fusion_ime_result_release.
 * Candidate text stays valid through release, even after engine destruction.
 */
fusion_ime_status fusion_ime_engine_predict(fusion_ime_engine engine, const fusion_ime_prediction_query *query, fusion_ime_result *out);
fusion_ime_status fusion_ime_prediction_count(fusion_ime_result result, size_t *out);
fusion_ime_status fusion_ime_prediction_candidate(fusion_ime_result result, size_t index, fusion_ime_prediction *out);
/* Call only after the next word is committed. Pass the original query context,
 * including its privacy flag. Other languages and private input are ignored.
 * limit is unused here. Feedback is stored on this engine during the session.
 */
fusion_ime_status fusion_ime_engine_record_prediction(fusion_ime_engine engine, const fusion_ime_prediction_query *query, fusion_ime_utf8 selected, fusion_ime_language selected_language);

typedef uint32_t fusion_ime_key_kind;
#define FUSION_IME_KEY_CHARACTER 0
#define FUSION_IME_KEY_BACKSPACE 1
#define FUSION_IME_KEY_ESCAPE 2
#define FUSION_IME_KEY_ENTER 3
#define FUSION_IME_KEY_TAB 4
#define FUSION_IME_KEY_LEFT 5
#define FUSION_IME_KEY_RIGHT 6
#define FUSION_IME_KEY_UP 7
#define FUSION_IME_KEY_DOWN 8
#define FUSION_IME_KEY_PAGE_UP 9
#define FUSION_IME_KEY_PAGE_DOWN 10

#define FUSION_IME_MOD_SHIFT (UINT32_C(1) << 0)
#define FUSION_IME_MOD_CONTROL (UINT32_C(1) << 1)
#define FUSION_IME_MOD_ALT (UINT32_C(1) << 2)
#define FUSION_IME_MOD_COMMAND (UINT32_C(1) << 3)
#define FUSION_IME_MOD_REPEAT (UINT32_C(1) << 4)

typedef struct {
    fusion_ime_key_kind kind;
    uint32_t character; /* Unicode scalar for CHARACTER (including space), zero otherwise. */
    uint32_t modifiers; /* FUSION_IME_MOD_* mask. */
} fusion_ime_key_event;

typedef uint32_t fusion_ime_paging_direction;
#define FUSION_IME_PAGING_NONE 0
#define FUSION_IME_PAGING_PREVIOUS 1
#define FUSION_IME_PAGING_NEXT 2

#define FUSION_IME_SESSION_NO_CONTEXT (UINT32_C(1) << 0)
#define FUSION_IME_SESSION_ALLOW_LEARNING (UINT32_C(1) << 1)

typedef struct {
    fusion_ime_utf8 commit; /* Insert when nonempty. May start with an automatic space. */
    fusion_ime_utf8 selected;
    fusion_ime_utf8 remaining;
    size_t candidate_count;
    size_t page_index; /* Zero-based. */
    fusion_ime_language forced_language; /* AUTO when no language is forced. */
    uint32_t punctuation_mode; /* FUSION_IME_PUNCT_* mode. */
    uint8_t handled;
    uint8_t has_previous;
    uint8_t has_next;
} fusion_ime_session_view;

typedef struct {
    fusion_ime_candidate candidate;
    uint8_t needs_kana_note; /* Show the full kana reading of a Japanese word containing kanji, unless it has a loanword annotation. */
} fusion_ime_session_candidate_view;

typedef uint32_t fusion_ime_punctuation_repeat;
#define FUSION_IME_REPEAT_DISABLED 0
#define FUSION_IME_REPEAT_TRACK 1
#define FUSION_IME_REPEAT_CONTINUE 2

typedef struct {
    fusion_ime_session_view view;
    size_t delete_before; /* Unicode scalar values in the preceding punctuation suffix. */
    fusion_ime_utf8 punctuation_suffix; /* Borrowed trailing substring of view.commit, or empty. */
} fusion_ime_session_edit;

/* A session belongs to its creating engine. Destroy all sessions before the
 * engine, or engine destruction returns INVALID_ARGUMENT. Invalid, stale and
 * wrong-type tokens (including repeated destruction) return INVALID_HANDLE.
 * Serialize session calls with one another and with calls on their engine.
 *
 * Text views are borrowed until the next key, mode change, select, clear, prediction publication,
 * refresh or destroy call on that session. Candidate reads can be repeated during this
 * lifetime. Copy bytes before retaining them or passing them to a mutating
 * call on the same session. The caller owns the output structs.
 *
 * Pass text before the marked range (before the cursor when idle). Set
 * NO_CONTEXT with empty before if it is unavailable. Empty before without
 * that flag is a readable empty prefix. Pass ALLOW_LEARNING throughout an
 * ordinary composition to enable feedback as selections complete.
 */
fusion_ime_status fusion_ime_session_create(fusion_ime_engine engine, fusion_ime_session *out);
/* Opt-in staged commits. For each nonempty edit, accept it once after applying
 * the text to the host, before sending the next event. Acceptance records learning
 * and writes 1 if a prediction query is pending. Publish that query only if the
 * document and caret are unchanged. A subsequent session edit cancels the pending
 * query. The published view is for candidates only, with no new host edit. */
fusion_ime_status fusion_ime_session_create_staged(fusion_ime_engine engine, fusion_ime_session *out);
fusion_ime_status fusion_ime_session_accept_commit(fusion_ime_session session, uint8_t *out);
fusion_ime_status fusion_ime_session_publish_prediction(fusion_ime_session session, fusion_ime_session_view *out);
fusion_ime_status fusion_ime_session_destroy(fusion_ime_session session);
/* ABI 15. Classify a key during composition without changing session state
 * or invalidating borrowed views. Pass 1 for host_has_previous when an earlier
 * host subpage is available, or 0 otherwise. Minus can page to a host or
 * session page before it is considered as a Japanese long vowel. A direction
 * can be returned at the first or last page, where the key may leave it in place.
 */
fusion_ime_status fusion_ime_session_paging_direction(fusion_ime_session session, fusion_ime_key_event event, uint8_t host_has_previous, fusion_ime_paging_direction *out);
fusion_ime_status fusion_ime_session_key(fusion_ime_session session, fusion_ime_key_event event, fusion_ime_utf8 before, uint32_t flags, fusion_ime_session_view *out);
/* ABI 7. Pass TRACK to start a punctuation cycle. Pass CONTINUE only after
 * the same punctuation key within the configured time window, with the
 * cursor still immediately after the unchanged suffix. Replace delete_before
 * scalars with view.commit. Clear the session's edit history on host changes
 * that invalidate the suffix. OS auto-repeat is a separate key modifier.
 */
fusion_ime_status fusion_ime_session_key_with_punctuation(fusion_ime_session session, fusion_ime_key_event event, fusion_ime_utf8 before, uint32_t flags, fusion_ime_punctuation_repeat repeat, fusion_ime_session_edit *out);
/* ABI 7. Pass 0 for fusion mode or 1 for direct English. If the mode changes
 * during composition, commit contains the original keys. In direct English
 * mode, all keys pass through to the host. Clearing preserves the mode.
 */
fusion_ime_status fusion_ime_session_set_english_mode(fusion_ime_session session, uint8_t enabled, fusion_ime_session_view *out);
/* The same zero-based index used by session_candidate. */
fusion_ime_status fusion_ime_session_select(fusion_ime_session session, size_t index, fusion_ime_utf8 before, uint32_t flags, fusion_ime_session_view *out);
/* ABI 9. Reports 1 for the single page of after-commit predictions, or 0 for
   ordinary input. Predictions use session_candidate and session_select. */
fusion_ime_status fusion_ime_session_is_predicting(fusion_ime_session session, uint8_t *out);

/* ABI 12. Reports 1 at the 128-key limit, including a partially selected prefix.
 * Further composition keys are handled without changing the buffer. Removing a key,
 * committing, or cancelling clears the flag. Partial selections still count. */
fusion_ime_status fusion_ime_session_is_composition_full(fusion_ime_session session, uint8_t *out);
/* ABI 11. Returns 1 once per observed memory status change. Call after handling
 * a session event, or from a host timer. This advances any scheduled retry.
 */
fusion_ime_status fusion_ime_session_take_memory_status_changed(fusion_ime_session session, uint8_t *out);
/* Call when focus or cursor position changes, including between input fields. */
fusion_ime_status fusion_ime_session_clear(fusion_ime_session session, fusion_ime_session_view *out);
/* Call after updating engine settings or dictionaries to rebuild the active
 * first page. A partially selected prefix is restored to its original keys.
 * The only applicable flag for this call is NO_CONTEXT.
 */
fusion_ime_status fusion_ime_session_refresh(fusion_ime_session session, fusion_ime_utf8 before, uint32_t flags, fusion_ime_session_view *out);
fusion_ime_status fusion_ime_session_candidate(fusion_ime_session session, size_t index, fusion_ime_session_candidate_view *out);
/* Copies the display note for the same index as session_candidate. A capacity
 * of max(candidate.reading.len, candidate.annotation.len) is sufficient by
 * default. With SHOW_SHAPE_CODES, allow at least SHAPE_NOTE_MAX_BYTES as well.
 * The buffer and out_len must be writable and disjoint from each other and
 * from borrowed session data. On success, out_len receives the number of UTF-8
 * bytes written (no NUL terminator). A null buffer is valid for an empty
 * result. Insufficient capacity or an invalid index returns OUT_OF_RANGE.
 */
fusion_ime_status fusion_ime_session_candidate_note(fusion_ime_session session, size_t index, uint8_t *bytes, size_t capacity, size_t *out_len);

#ifdef __cplusplus
}
#endif

#endif
