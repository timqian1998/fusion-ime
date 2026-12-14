#include "fusion_ime.h"

#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static fusion_ime_utf8 utf8(const char *text) {
    fusion_ime_utf8 view = {(const uint8_t *)text, strlen(text)};
    return view;
}

static void expect(fusion_ime_status status, const char *call) {
    if (status != FUSION_IME_OK) {
        fprintf(stderr, "%s failed with status %d\n", call, (int)status);
        assert(status == FUSION_IME_OK);
    }
}

#define CHECK(call) expect((call), #call)

static int equal_text(fusion_ime_utf8 view, const char *text) {
    return view.len == strlen(text) && (view.len == 0 || memcmp(view.data, text, view.len) == 0);
}

static fusion_ime_session_view press(fusion_ime_session session, fusion_ime_key_kind kind,
        uint32_t character, uint32_t modifiers, const char *before) {
    fusion_ime_key_event event = {kind, character, modifiers};
    fusion_ime_session_view view;
    CHECK(fusion_ime_session_key(session, event, utf8(before), 0, &view));
    return view;
}

static fusion_ime_session_view type_keys(fusion_ime_session session, const char *keys) {
    fusion_ime_session_view view = {0};
    for (const char *key = keys; *key; ++key) {
        view = press(session, FUSION_IME_KEY_CHARACTER, (uint8_t)*key, 0, "");
        assert(view.handled && view.commit.len == 0);
    }
    assert(equal_text(view.remaining, keys));
    return view;
}

static size_t find_candidate(fusion_ime_session session, size_t count,
        const char *text, size_t covered_keys) {
    for (size_t i = 0; i < count; ++i) {
        fusion_ime_session_candidate_view entry;
        CHECK(fusion_ime_session_candidate(session, i, &entry));
        if (entry.candidate.covered_keys == covered_keys && equal_text(entry.candidate.text, text)) {
            return i;
        }
    }
    fprintf(stderr, "Missing session candidate %s\n", text);
    abort();
}

static void check_session_extensions(fusion_ime_session session) {
    const fusion_ime_key_event comma = {FUSION_IME_KEY_CHARACTER, ',', 0};
    const fusion_ime_key_event caret = {FUSION_IME_KEY_CHARACTER, '^', 0};
    const fusion_ime_utf8 empty = {NULL, 0};
    fusion_ime_session_edit edit;
    fusion_ime_session_view view;

    CHECK(fusion_ime_session_clear(session, &view));
    CHECK(fusion_ime_session_key_with_punctuation(session, comma, utf8("like"), 0,
        FUSION_IME_REPEAT_TRACK, &edit));
    assert(edit.view.handled && equal_text(edit.view.commit, ",") && edit.delete_before == 0);
    assert(equal_text(edit.punctuation_suffix, ","));
    CHECK(fusion_ime_session_key_with_punctuation(session, comma, empty, FUSION_IME_SESSION_NO_CONTEXT,
        FUSION_IME_REPEAT_CONTINUE, &edit));
    assert(edit.view.handled && edit.delete_before == 1 && equal_text(edit.view.commit, "\xef\xbc\x8c"));
    CHECK(fusion_ime_session_key_with_punctuation(session, comma, empty, FUSION_IME_SESSION_NO_CONTEXT,
        FUSION_IME_REPEAT_CONTINUE, &edit));
    assert(edit.delete_before == 1 && equal_text(edit.punctuation_suffix, "\xe3\x80\x81"));
    CHECK(fusion_ime_session_key_with_punctuation(session, comma, empty, FUSION_IME_SESSION_NO_CONTEXT,
        FUSION_IME_REPEAT_CONTINUE, &edit));
    assert(edit.delete_before == 1 && equal_text(edit.punctuation_suffix, ","));
    CHECK(fusion_ime_session_key_with_punctuation(session, caret, utf8("\xe4\xb8\xad"), 0,
        FUSION_IME_REPEAT_TRACK, &edit));
    assert(equal_text(edit.punctuation_suffix, "\xe2\x80\xa6\xe2\x80\xa6"));
    CHECK(fusion_ime_session_key_with_punctuation(session, caret, empty, FUSION_IME_SESSION_NO_CONTEXT,
        FUSION_IME_REPEAT_CONTINUE, &edit));
    assert(edit.delete_before == 2 && equal_text(edit.view.commit, "^"));
    assert(fusion_ime_session_key_with_punctuation(session, comma, empty, 0, 3, &edit)
        == FUSION_IME_INVALID_ARGUMENT);

    type_keys(session, "LiKe");
    CHECK(fusion_ime_session_set_english_mode(session, 1, &view));
    assert(view.handled && equal_text(view.commit, "LiKe") && view.remaining.len == 0);
    CHECK(fusion_ime_session_clear(session, &view));
    view = press(session, FUSION_IME_KEY_CHARACTER, 'a', 0, "");
    assert(!view.handled && view.commit.len == 0);
    CHECK(fusion_ime_session_key_with_punctuation(session, comma, utf8("\xe4\xb8\xad"), 0,
        FUSION_IME_REPEAT_TRACK, &edit));
    assert(!edit.view.handled && edit.punctuation_suffix.len == 0 && edit.delete_before == 0);
    assert(fusion_ime_session_set_english_mode(session, 2, &view) == FUSION_IME_INVALID_ARGUMENT);
    CHECK(fusion_ime_session_set_english_mode(session, 0, &view));
    view = press(session, FUSION_IME_KEY_CHARACTER, 'a', 0, "");
    assert(view.handled && equal_text(view.remaining, "a"));
    CHECK(fusion_ime_session_clear(session, &view));
}

static void check_language_switches(const char *directory, fusion_ime_settings settings) {
    const fusion_ime_utf8 empty = {NULL, 0};
    fusion_ime_engine engine = 0;
    fusion_ime_session session = 0;
    fusion_ime_session_view view;
    fusion_ime_session_candidate_view candidate;
    const uint32_t all = settings.languages;

    /* Omitting the compatibility bit does not disable Chinese. */
    settings.languages = FUSION_IME_ENABLE_ENGLISH;
    CHECK(fusion_ime_engine_create(&settings, &engine));
    CHECK(fusion_ime_engine_attach_directory(engine, utf8(directory)));
    CHECK(fusion_ime_session_create(engine, &session));
    type_keys(session, "made");
    view = press(session, FUSION_IME_KEY_TAB, 0, 0, "");
    assert(view.handled && view.forced_language == FUSION_IME_LANGUAGE_CHINESE);
    view = press(session, FUSION_IME_KEY_TAB, 0, 0, "");
    assert(view.handled && view.forced_language == FUSION_IME_LANGUAGE_ENGLISH);

    settings.languages = 0;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_session_refresh(session, empty, 0, &view));
    assert(view.forced_language == FUSION_IME_LANGUAGE_AUTO && view.candidate_count > 0);
    CHECK(fusion_ime_session_candidate(session, 0, &candidate));
    assert(candidate.candidate.language == FUSION_IME_LANGUAGE_CHINESE);
    view = press(session, FUSION_IME_KEY_TAB, 0, 0, "");
    assert(!view.handled && equal_text(view.remaining, "made"));
    view = press(session, FUSION_IME_KEY_ENTER, 0, 0, "");
    assert(view.handled && equal_text(view.commit, "made"));
    view = press(session, FUSION_IME_KEY_CHARACTER, ',', 0, "\xe3\x81\xa7\xe3\x81\x99");
    assert(view.handled && equal_text(view.commit, "\xef\xbc\x8c"));

    settings.languages = all;
    settings.abi_version = 7;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    type_keys(session, "tsunami");
    CHECK(fusion_ime_session_candidate(session, 0, &candidate));
    assert(candidate.candidate.language == FUSION_IME_LANGUAGE_JAPANESE);
    CHECK(fusion_ime_session_destroy(session));
    CHECK(fusion_ime_engine_destroy(engine));
}

static void check_paging(fusion_ime_settings settings) {
    /* Model a buffer allocated with the ABI 14 header, with a canary after it. */
    struct {
        uint32_t size;
        uint32_t version;
        uint32_t input[6];
        fusion_ime_utf8 scheme;
        uint32_t punctuation_and_prediction[3];
        size_t candidate_size;
        uint32_t canary;
    } legacy = {0};
    const uint32_t legacy_size = (uint32_t)offsetof(fusion_ime_settings, paging_flags);
    fusion_ime_settings *legacy_settings = (fusion_ime_settings *)&legacy;
    fusion_ime_engine engine;
    fusion_ime_session session;
    fusion_ime_session_view view;
    fusion_ime_paging_direction direction;
    const fusion_ime_key_event right = {FUSION_IME_KEY_RIGHT, 0, 0};
    const fusion_ime_key_event greater = {FUSION_IME_KEY_CHARACTER, '>', FUSION_IME_MOD_SHIFT};
    const fusion_ime_key_event equal = {FUSION_IME_KEY_CHARACTER, '=', 0};
    const fusion_ime_key_event minus = {FUSION_IME_KEY_CHARACTER, '-', 0};
    const uint32_t flags[] = {
        FUSION_IME_PAGING_ARROWS, FUSION_IME_PAGING_BRACKETS, FUSION_IME_PAGING_MINUS_EQUAL
    };
    const fusion_ime_key_event events[] = {right, greater, equal};

    assert((size_t)((uint8_t *)&legacy.canary - (uint8_t *)&legacy) == legacy_size);
    legacy.canary = 0xfeed1234;
    CHECK(fusion_ime_settings_default(legacy_size, legacy_settings));
    assert(legacy.size == legacy_size && legacy.version == 14 && legacy.canary == 0xfeed1234);
    CHECK(fusion_ime_engine_create(legacy_settings, &engine));
    CHECK(fusion_ime_session_create(engine, &session));
    view = type_keys(session, "ku");
    CHECK(fusion_ime_session_paging_direction(session, right, 0, &direction));
    assert(direction == FUSION_IME_PAGING_NEXT);
    CHECK(fusion_ime_session_paging_direction(session, greater, 0, &direction));
    assert(direction == FUSION_IME_PAGING_NEXT);
    CHECK(fusion_ime_session_paging_direction(session, equal, 0, &direction));
    assert(direction == FUSION_IME_PAGING_NONE);
    CHECK(fusion_ime_session_paging_direction(session, minus, 1, &direction));
    assert(direction == FUSION_IME_PAGING_NONE);
    assert(equal_text(view.remaining, "ku"));

    for (size_t i = 0; i < sizeof(flags) / sizeof(*flags); ++i) {
        settings.paging_flags = flags[i];
        CHECK(fusion_ime_engine_update_settings(engine, &settings));
        for (size_t j = 0; j < sizeof(events) / sizeof(*events); ++j) {
            fusion_ime_paging_direction expected = i == j ? FUSION_IME_PAGING_NEXT : FUSION_IME_PAGING_NONE;
            CHECK(fusion_ime_session_paging_direction(session, events[j], 0, &direction));
            assert(direction == expected);
        }
    }
    CHECK(fusion_ime_session_paging_direction(session, minus, 0, &direction));
    assert(direction == FUSION_IME_PAGING_NONE);
    CHECK(fusion_ime_session_paging_direction(session, minus, 1, &direction));
    assert(direction == FUSION_IME_PAGING_PREVIOUS);
    assert(fusion_ime_session_paging_direction(session, minus, 2, &direction) == FUSION_IME_INVALID_ARGUMENT);
    view = press(session, FUSION_IME_KEY_CHARACTER, '-', 0, "");
    assert(view.handled && equal_text(view.remaining, "ku-"));
    settings.paging_flags |= UINT32_C(8);
    assert(fusion_ime_engine_update_settings(engine, &settings) == FUSION_IME_INVALID_ARGUMENT);
    CHECK(fusion_ime_session_destroy(session));
    CHECK(fusion_ime_engine_destroy(engine));
}

static void check_session(const char *directory, fusion_ime_settings settings) {
    const char *china = "\xe4\xb8\xad\xe5\x9b\xbd";
    const char *small = "\xe5\xb0\x8f";
    const char *he = "\xe5\x92\x8c";
    const fusion_ime_utf8 empty = {NULL, 0};
    const fusion_ime_utf8 malformed = {(const uint8_t *)"\xff", 1};
    fusion_ime_engine engine = 0;
    fusion_ime_session session = 0, other = 0;
    fusion_ime_session_view view;
    fusion_ime_session_candidate_view entry;
    const fusion_ime_key_event invalid_kind = {99, 0, 0};
    const fusion_ime_key_event invalid_scalar = {FUSION_IME_KEY_CHARACTER, 0xd800, 0};
    const fusion_ime_key_event letter = {FUSION_IME_KEY_CHARACTER, 'a', 0};

    CHECK(fusion_ime_engine_create(&settings, &engine));
    fusion_ime_settings legacy = settings;
    legacy.abi_version = 6;
    CHECK(fusion_ime_engine_update_settings(engine, &legacy));
    CHECK(fusion_ime_engine_attach_directory(engine, utf8(directory)));
    CHECK(fusion_ime_session_create(engine, &session));
    CHECK(fusion_ime_session_create(engine, &other));
    check_session_extensions(session);
    assert(fusion_ime_engine_destroy(engine) == FUSION_IME_INVALID_ARGUMENT);
    assert(fusion_ime_session_create(engine, NULL) == FUSION_IME_NULL_POINTER);
    assert(fusion_ime_session_create(session, &other) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_session_clear(engine, &view) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_session_key(session, invalid_kind, empty, 0, &view) == FUSION_IME_INVALID_ARGUMENT);
    assert(fusion_ime_session_key(session, invalid_scalar, empty, 0, &view) == FUSION_IME_INVALID_ARGUMENT);
    assert(fusion_ime_session_key(session, letter, malformed, 0, &view) == FUSION_IME_INVALID_UTF8);
    assert(fusion_ime_session_key(session, letter, utf8("hello"), FUSION_IME_SESSION_NO_CONTEXT,
        &view) == FUSION_IME_INVALID_ARGUMENT);
    assert(fusion_ime_session_key(session, letter, empty, 0, NULL) == FUSION_IME_NULL_POINTER);
    assert(fusion_ime_session_select(session, 0, empty, 0, &view) == FUSION_IME_OUT_OF_RANGE);

    view = type_keys(session, "zhongguo");
    CHECK(fusion_ime_session_candidate(session, 0, &entry));
    assert(equal_text(view.remaining, "zhongguo"));
    assert(equal_text(entry.candidate.text, china));
    assert(!entry.needs_kana_note);
    size_t note_len = 1;
    CHECK(fusion_ime_session_candidate_note(session, 0, NULL, 0, &note_len));
    assert(note_len == 0);
    CHECK(fusion_ime_session_clear(other, &view));
    assert(view.remaining.len == 0 && view.candidate_count == 0);
    view = press(session, FUSION_IME_KEY_CHARACTER, ' ', 0, "");
    assert(view.handled && equal_text(view.commit, china) && view.remaining.len == 0);
    view = press(session, FUSION_IME_KEY_CHARACTER, '.', 0, "English");
    assert(!view.handled && view.commit.len == 0);

    view = type_keys(session, "arubaito");
    size_t original = find_candidate(session, view.candidate_count, "Arbeit", 8);
    const char *german = "\xe3\x80\x94\xe5\xbe\xb7\xe3\x80\x95";
    const char *annotation = "\xe3\x80\x94\xe5\xbe\xb7\xe3\x80\x95" "Arbeit";
    CHECK(fusion_ime_session_candidate(session, original, &entry));
    assert(equal_text(entry.candidate.annotation, annotation));
    uint8_t note[9];
    assert(fusion_ime_session_candidate_note(session, original, note, 1, &note_len) == FUSION_IME_OUT_OF_RANGE);
    assert(fusion_ime_session_candidate_note(session, original, NULL, sizeof(note), &note_len) == FUSION_IME_NULL_POINTER);
    CHECK(fusion_ime_session_candidate_note(session, original, note, sizeof(note), &note_len));
    assert(note_len == sizeof(note) && memcmp(note, german, note_len) == 0);
    CHECK(fusion_ime_session_clear(session, &view));

    type_keys(session, "made");
    view = press(session, FUSION_IME_KEY_TAB, 0, 0, "");
    assert(view.handled && view.forced_language == FUSION_IME_LANGUAGE_CHINESE);
    view = press(session, FUSION_IME_KEY_TAB, 0, 0, "");
    assert(view.handled && view.forced_language == FUSION_IME_LANGUAGE_JAPANESE);
    assert(view.candidate_count > 0);
    for (size_t i = 0; i < view.candidate_count; ++i) {
        CHECK(fusion_ime_session_candidate(session, i, &entry));
        assert(entry.candidate.language == FUSION_IME_LANGUAGE_JAPANESE);
    }
    CHECK(fusion_ime_session_clear(session, &view));
    type_keys(session, "zhongguo");
    view = press(session, FUSION_IME_KEY_CHARACTER, ',', 0, "");
    assert(view.handled && equal_text(view.commit, "\xe4\xb8\xad\xe5\x9b\xbd\xef\xbc\x8c"));
    view = press(session, FUSION_IME_KEY_CHARACTER, '.', FUSION_IME_MOD_CONTROL, "");
    assert(view.handled && view.punctuation_mode == FUSION_IME_PUNCT_ALWAYS_FULLWIDTH);
    view = press(session, FUSION_IME_KEY_CHARACTER, '.', FUSION_IME_MOD_CONTROL | FUSION_IME_MOD_REPEAT, "");
    assert(view.punctuation_mode == FUSION_IME_PUNCT_ALWAYS_FULLWIDTH);
    view = press(session, FUSION_IME_KEY_CHARACTER, ',', 0, "hello");
    assert(view.handled && equal_text(view.commit, "\xef\xbc\x8c"));
    view = press(session, FUSION_IME_KEY_CHARACTER, '.', FUSION_IME_MOD_CONTROL, "");
    assert(view.handled && view.punctuation_mode == FUSION_IME_PUNCT_FOLLOW_LANGUAGE);

    settings.input_mode = FUSION_IME_INPUT_SHUANGPIN;
    settings.shuangpin_scheme = utf8("xiaohe");
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_session_refresh(session, empty, FUSION_IME_SESSION_NO_CONTEXT, &view));
    assert(view.punctuation_mode == FUSION_IME_PUNCT_FOLLOW_LANGUAGE);
    view = type_keys(session, "jpgz");
    assert(view.has_next && !view.has_previous && view.page_index == 0);
    view = press(session, FUSION_IME_KEY_PAGE_DOWN, 0, 0, "");
    assert(view.handled && view.has_previous && view.page_index == 1 && view.candidate_count > 0);
    view = press(session, FUSION_IME_KEY_LEFT, 0, 0, "");
    assert(!view.has_previous && view.page_index == 0 && equal_text(view.remaining, "jpgz"));
    CHECK(fusion_ime_session_clear(session, &view));

    view = type_keys(session, "xnhe");
    size_t index = find_candidate(session, view.candidate_count, small, 2);
    CHECK(fusion_ime_session_select(session, index, empty, 0, &view));
    assert(view.handled && equal_text(view.selected, small) && equal_text(view.remaining, "he"));
    assert(view.commit.len == 0);
    index = find_candidate(session, view.candidate_count, he, 2);
    view = press(session, FUSION_IME_KEY_CHARACTER, (uint32_t)('1' + index), 0, "");
    assert(view.handled && equal_text(view.commit, "\xe5\xb0\x8f\xe5\x92\x8c"));
    assert(view.selected.len == 0 && view.remaining.len == 0 && view.candidate_count == 0);
    assert(fusion_ime_session_candidate(session, 0, &entry) == FUSION_IME_OUT_OF_RANGE);

    CHECK(fusion_ime_session_destroy(session));
    assert(fusion_ime_session_destroy(session) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_session_clear(session, &view) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_engine_destroy(engine) == FUSION_IME_INVALID_ARGUMENT);
    CHECK(fusion_ime_session_destroy(other));
    CHECK(fusion_ime_engine_destroy(engine));
    assert(fusion_ime_session_create(engine, &session) == FUSION_IME_INVALID_HANDLE);
}

static void check_punctuation(fusion_ime_engine engine, fusion_ime_settings settings) {
    const fusion_ime_utf8 empty = {NULL, 0};
    const fusion_ime_utf8 malformed = {(const uint8_t *)"\xff", 1};
    fusion_ime_punctuation result;
    fusion_ime_composition_action action;
    fusion_ime_result address = 0;
    fusion_ime_candidate raw;
    size_t count = 0;
    CHECK(fusion_ime_engine_punctuate(engine, ',', utf8("\xe6\x88\x91"), 0, 0, 0, &result));
    assert(result.language == FUSION_IME_LANGUAGE_CHINESE);
    assert(result.text_len == 3 && memcmp(result.text, "\xef\xbc\x8c", 3) == 0);
    CHECK(fusion_ime_engine_punctuate(engine, '^', empty, 0, 0, 0, &result));
    assert(result.text_len == 6 && memcmp(result.text, "\xe2\x80\xa6\xe2\x80\xa6", 6) == 0);
    CHECK(fusion_ime_engine_punctuate(engine, ',', utf8("hello "), 0, 0,
        FUSION_IME_PUNCT_AUTOMATIC_SPACE, &result));
    assert(result.text_len == 1 && result.text[0] == ',' && result.delete_before == 1);

    CHECK(fusion_ime_engine_punctuate(engine, '"', empty, FUSION_IME_LANGUAGE_JAPANESE, 0,
        FUSION_IME_PUNCT_NO_CONTEXT, &result));
    assert(result.next_quote_flags == FUSION_IME_PUNCT_DOUBLE_QUOTE_OPEN);
    CHECK(fusion_ime_engine_punctuate(engine, '"', empty, FUSION_IME_LANGUAGE_JAPANESE, 0,
        FUSION_IME_PUNCT_NO_CONTEXT | result.next_quote_flags, &result));
    assert(result.text_len == 3 && memcmp(result.text, "\xe2\x80\x9d", 3) == 0);
    assert(result.next_quote_flags == 0);

    CHECK(fusion_ime_engine_composition_action(engine, '.', utf8("www"), &action));
    assert(action == FUSION_IME_ACTION_VERBATIM);
    CHECK(fusion_ime_engine_query(engine, utf8("www."), empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &address));
    CHECK(fusion_ime_result_count(address, FUSION_IME_LIST_FINAL, &count));
    assert(count == 1);
    CHECK(fusion_ime_result_candidate(address, FUSION_IME_LIST_FINAL, 0, &raw));
    assert(raw.source == FUSION_IME_SOURCE_RAW_INPUT);
    assert(raw.covered_keys == 4);
    assert(raw.text.len == 4 && memcmp(raw.text.data, "www.", 4) == 0);
    CHECK(fusion_ime_result_release(address));
    CHECK(fusion_ime_engine_composition_action(engine, ',', utf8("nihao"), &action));
    assert(action == FUSION_IME_ACTION_PUNCTUATION);
    assert(fusion_ime_engine_punctuate(engine, ',', empty, 0, 0, 0, NULL) == FUSION_IME_NULL_POINTER);
    assert(fusion_ime_engine_punctuate(engine, ',', malformed, 0, 0, 0, &result) == FUSION_IME_INVALID_UTF8);
    assert(fusion_ime_engine_composition_action(engine, ',', malformed, &action) == FUSION_IME_INVALID_UTF8);

    settings.abi_version = 5;
    assert(fusion_ime_engine_update_settings(engine, &settings) == FUSION_IME_ABI_MISMATCH);
    settings.abi_version = FUSION_IME_ABI_VERSION;
    settings.punctuation_mode = FUSION_IME_PUNCT_ALWAYS_HALFWIDTH;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_engine_punctuate(engine, ',', empty, 0, FUSION_IME_LANGUAGE_JAPANESE, 0, &result));
    assert(result.text_len == 1 && result.text[0] == ',');

    settings.punctuation_mode = FUSION_IME_PUNCT_ALWAYS_FULLWIDTH;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_engine_punctuate(engine, ',', utf8("hello"), 0, 0, 0, &result));
    assert(result.text_len == 3 && memcmp(result.text, "\xef\xbc\x8c", 3) == 0);
    CHECK(fusion_ime_engine_punctuate(engine, '.', utf8("3"), 0, 0, 0, &result));
    assert(result.text_len == 3 && memcmp(result.text, "\xe3\x80\x82", 3) == 0);
}

static void check_composition_full(fusion_ime_settings settings) {
    const fusion_ime_utf8 empty = {NULL, 0};
    const fusion_ime_key_event letter = {FUSION_IME_KEY_CHARACTER, 'a', 0};
    const fusion_ime_key_event backspace = {FUSION_IME_KEY_BACKSPACE, 0, 0};
    fusion_ime_engine engine;
    fusion_ime_session session;
    fusion_ime_session_view view;
    uint8_t full = 0;
    CHECK(fusion_ime_engine_create(&settings, &engine));
    CHECK(fusion_ime_session_create(engine, &session));
    assert(fusion_ime_session_is_composition_full(engine, &full) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_session_is_composition_full(session, NULL) == FUSION_IME_NULL_POINTER);
    for (size_t i = 0; i < 129; ++i) {
        CHECK(fusion_ime_session_key(session, letter, empty, 0, &view));
        CHECK(fusion_ime_session_is_composition_full(session, &full));
        assert(full == (i >= 127));
        assert(view.handled && view.commit.len == 0);
        assert(view.remaining.len == (i >= 127 ? 128 : i + 1));
    }
    CHECK(fusion_ime_session_key(session, backspace, empty, 0, &view));
    CHECK(fusion_ime_session_is_composition_full(session, &full));
    assert(!full && view.remaining.len == 127);
    CHECK(fusion_ime_session_destroy(session));
    CHECK(fusion_ime_engine_destroy(engine));
}

static void check_prediction_session(const char *directory, fusion_ime_settings settings) {
    const fusion_ime_utf8 empty = {NULL, 0};
    const uint32_t learning = FUSION_IME_SESSION_ALLOW_LEARNING;
    const fusion_ime_key_event digit = {FUSION_IME_KEY_CHARACTER, '1', 0};
    const fusion_ime_key_event space = {FUSION_IME_KEY_CHARACTER, ' ', 0};
    fusion_ime_session_candidate_view candidate;
    fusion_ime_session_view view;
    fusion_ime_engine engine = 0;
    fusion_ime_session session = 0;
    uint8_t predicting = 0;

    settings.prediction_flags &= ~FUSION_IME_PREDICT_AFTER_COMMIT;
    for (uint32_t version = 6; version < FUSION_IME_ABI_VERSION; ++version) {
        settings.abi_version = version;
        CHECK(fusion_ime_engine_create(&settings, &engine));
        CHECK(fusion_ime_engine_attach_directory(engine, utf8(directory)));
        CHECK(fusion_ime_session_create(engine, &session));
        view = type_keys(session, "thank");
        const size_t index = find_candidate(session, view.candidate_count, "thank", 5);
        CHECK(fusion_ime_session_select(session, index, empty, learning, &view));
        assert(view.handled && equal_text(view.commit, "thank") && view.candidate_count == 0);
        CHECK(fusion_ime_session_key(session, digit, utf8("thank"), learning, &view));
        assert(!view.handled && view.commit.len == 0);
        CHECK(fusion_ime_session_destroy(session));
        CHECK(fusion_ime_engine_destroy(engine));
    }

    settings.abi_version = FUSION_IME_ABI_VERSION;
    settings.prediction_flags |= FUSION_IME_PREDICT_AFTER_COMMIT;
    CHECK(fusion_ime_engine_create(&settings, &engine));
    CHECK(fusion_ime_engine_attach_directory(engine, utf8(directory)));
    CHECK(fusion_ime_session_create(engine, &session));
    assert(fusion_ime_session_is_predicting(engine, &predicting) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_session_is_predicting(session, NULL) == FUSION_IME_NULL_POINTER);
    for (unsigned int i = 0; i < 2; ++i) {
        for (const char *key = "thank"; *key; ++key) {
            const fusion_ime_key_event event = {FUSION_IME_KEY_CHARACTER, (uint8_t)*key, 0};
            CHECK(fusion_ime_session_key(session, event, empty, learning, &view));
        }
        const size_t index = find_candidate(session, view.candidate_count, "thank", 5);
        CHECK(fusion_ime_session_select(session, index, empty, learning, &view));
        assert(equal_text(view.commit, "thank") && view.remaining.len == 0 && view.selected.len == 0);
        CHECK(fusion_ime_session_is_predicting(session, &predicting));
        assert(predicting && view.candidate_count == 2 && !view.has_next);
        CHECK(fusion_ime_session_candidate(session, 0, &candidate));
        assert(candidate.candidate.source == FUSION_IME_SOURCE_AFTER_COMMIT_PREDICTION);
        assert(candidate.candidate.covered_keys == 0 && equal_text(candidate.candidate.text, "you"));
        CHECK(fusion_ime_session_key(session, i == 0 ? digit : space, utf8("thank"), learning, &view));
        assert(view.handled == (i == 0));
        assert(equal_text(view.commit, i == 0 ? " you" : ""));
        CHECK(fusion_ime_session_is_predicting(session, &predicting));
        assert(!predicting && view.candidate_count == 0);
    }
    CHECK(fusion_ime_session_destroy(session));
    CHECK(fusion_ime_engine_destroy(engine));
}

static void check_memory(const char *directory, fusion_ime_settings settings) {
    const fusion_ime_utf8 keys = utf8("zhongguo");
    const fusion_ime_utf8 empty = {NULL, 0};
    const size_t path_size = strlen(directory) + sizeof("/c-smoke-memory.tsv");
    char *path = malloc(path_size);
    char *tsv = malloc(path_size);
    assert(path != NULL && tsv != NULL);
    assert(snprintf(path, path_size, "%s/c-smoke-memory.log", directory) > 0);
    assert(snprintf(tsv, path_size, "%s/c-smoke-memory.tsv", directory) > 0);
    fusion_ime_engine writer = 0, reader = 0;
    fusion_ime_result result = 0, observation = 0;
    fusion_ime_candidate candidate;
    for (uint32_t abi = 6; abi <= 10; ++abi) {
        settings.abi_version = abi;
        CHECK(fusion_ime_engine_create(&settings, &writer));
        CHECK(fusion_ime_engine_update_settings(writer, &settings));
        CHECK(fusion_ime_engine_attach_directory(writer, utf8(directory)));
        CHECK(fusion_ime_engine_query(writer, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
        CHECK(fusion_ime_result_candidate(result, FUSION_IME_LIST_FINAL, 0, &candidate));
        assert(candidate.language == FUSION_IME_LANGUAGE_CHINESE);
        CHECK(fusion_ime_result_release(result));
        CHECK(fusion_ime_engine_destroy(writer));
    }
    settings.abi_version = FUSION_IME_ABI_VERSION;
    CHECK(fusion_ime_engine_create(&settings, &writer));
    CHECK(fusion_ime_engine_create(&settings, &reader));
    CHECK(fusion_ime_engine_attach_directory(writer, utf8(directory)));
    CHECK(fusion_ime_engine_attach_directory(reader, utf8(directory)));
    fusion_ime_memory_status status;
    fusion_ime_memory_import_report imported;
    fusion_ime_memory_export_report exported;
    fusion_ime_memory_issue issue;
    fusion_ime_session session = 0;
    uint8_t changed = 0;
    uint8_t compacted = 1;
    CHECK(fusion_ime_session_create(writer, &session));
    CHECK(fusion_ime_session_take_memory_status_changed(session, &changed));
    assert(!changed);
    CHECK(fusion_ime_engine_memory_status(writer, &status));
    assert(!status.file_attached && !status.incognito && status.entries == 0);
    CHECK(fusion_ime_engine_maintain_memory(writer, &compacted));
    assert(!compacted);
    assert(fusion_ime_engine_maintain_memory(writer, NULL) == FUSION_IME_NULL_POINTER);
    assert(fusion_ime_engine_maintain_memory(session, &compacted) == FUSION_IME_INVALID_HANDLE);
    assert(status.last_error.code == FUSION_IME_MEMORY_NONE);
    assert(fusion_ime_engine_memory_status(writer, NULL) == FUSION_IME_NULL_POINTER);
    assert(fusion_ime_engine_memory_status(session, &status) == FUSION_IME_INVALID_HANDLE);
    CHECK(fusion_ime_engine_import_memory_report(writer, utf8(tsv), &imported));
    assert(imported.error.code == FUSION_IME_MEMORY_NOT_FOUND && imported.error.line == 0);
    assert(imported.error.message.len > 0 && imported.added == 0);
    CHECK(fusion_ime_engine_set_memory_file(writer, utf8(path)));
    CHECK(fusion_ime_session_take_memory_status_changed(session, &changed));
    assert(changed);
    CHECK(fusion_ime_session_take_memory_status_changed(session, &changed));
    assert(!changed);
    CHECK(fusion_ime_engine_clear_memory(writer));
    CHECK(fusion_ime_engine_set_memory_file(reader, utf8(path)));
    CHECK(fusion_ime_engine_query(writer, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
    CHECK(fusion_ime_engine_set_incognito(writer, 1));
    CHECK(fusion_ime_engine_memory_status(writer, &status));
    assert(status.file_attached && status.incognito);
    CHECK(fusion_ime_engine_import_memory_report(writer, utf8(tsv), &imported));
    assert(imported.error.code == FUSION_IME_MEMORY_INCOGNITO);
    CHECK(fusion_ime_engine_record_selection(writer, result, FUSION_IME_LIST_ENGLISH, 0, keys, 1));
    assert(fusion_ime_engine_export_memory(writer, utf8(tsv)) == FUSION_IME_IO_ERROR);
    CHECK(fusion_ime_engine_query(reader, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &observation));
    CHECK(fusion_ime_result_candidate(observation, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.language == FUSION_IME_LANGUAGE_CHINESE);
    CHECK(fusion_ime_result_release(observation));
    CHECK(fusion_ime_engine_set_incognito(writer, 0));
    CHECK(fusion_ime_engine_record_selection(writer, result, FUSION_IME_LIST_ENGLISH, 0, keys, 1));
    CHECK(fusion_ime_engine_export_memory(writer, utf8(tsv)));
    CHECK(fusion_ime_engine_export_memory_report(writer, utf8(tsv), &exported));
    assert(exported.written == 1 && exported.error.code == FUSION_IME_MEMORY_NONE);
    CHECK(fusion_ime_engine_import_memory_report(writer, utf8(tsv), &imported));
    assert(imported.error.code == FUSION_IME_MEMORY_NONE && imported.first_issue.code == FUSION_IME_MEMORY_NONE);
    assert(imported.added == 0 && imported.merged == 0 && imported.skipped == 1);
    for (size_t i = 0; i < 1600; ++i) {
        CHECK(fusion_ime_engine_record_selection(writer, result, FUSION_IME_LIST_ENGLISH, 0, keys, 1));
    }
    CHECK(fusion_ime_engine_maintain_memory(writer, &compacted));
    assert(compacted);
    CHECK(fusion_ime_engine_maintain_memory(writer, &compacted));
    assert(!compacted);
    CHECK(fusion_ime_engine_query(reader, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &observation));
    CHECK(fusion_ime_result_candidate(observation, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.language == FUSION_IME_LANGUAGE_ENGLISH);
    CHECK(fusion_ime_engine_delete_learning(writer, result, FUSION_IME_LIST_ENGLISH, 0, keys));
    CHECK(fusion_ime_result_release(result));
    CHECK(fusion_ime_result_release(observation));
    CHECK(fusion_ime_engine_query(reader, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &observation));
    CHECK(fusion_ime_result_candidate(observation, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.language == FUSION_IME_LANGUAGE_CHINESE);
    CHECK(fusion_ime_result_release(observation));
    CHECK(fusion_ime_engine_import_memory(writer, utf8(tsv)));
    CHECK(fusion_ime_engine_set_memory_file(writer, empty));
    CHECK(fusion_ime_engine_clear_memory(writer));
    assert(fusion_ime_engine_set_memory_file(writer, utf8(tsv)) == FUSION_IME_IO_ERROR);
    CHECK(fusion_ime_engine_memory_status(writer, &status));
    assert(!status.file_attached && status.unix_milliseconds > 0 && status.consecutive_failures == 1);
    assert(status.last_error.code == FUSION_IME_MEMORY_INVALID_JOURNAL);
    CHECK(fusion_ime_engine_retry_memory(writer, &issue));
    assert(issue.code == FUSION_IME_MEMORY_INVALID_JOURNAL && issue.message.len > 0);
    CHECK(fusion_ime_engine_memory_status(writer, &status));
    assert(status.consecutive_failures == 2);
    assert(remove(tsv) == 0);
    CHECK(fusion_ime_engine_retry_memory(writer, &issue));
    assert(issue.code == FUSION_IME_MEMORY_NONE);
    CHECK(fusion_ime_engine_memory_status(writer, &status));
    assert(status.file_attached && status.last_error.code == FUSION_IME_MEMORY_NONE);
    assert(status.unix_milliseconds == 0 && status.consecutive_failures == 0);
    CHECK(fusion_ime_session_destroy(session));
    CHECK(fusion_ime_engine_query(reader, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &observation));
    CHECK(fusion_ime_result_candidate(observation, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.language == FUSION_IME_LANGUAGE_ENGLISH);
    CHECK(fusion_ime_result_release(observation));
    CHECK(fusion_ime_engine_clear_memory(reader));
    CHECK(fusion_ime_engine_destroy(reader));
    CHECK(fusion_ime_engine_destroy(writer));
    free(path);
    free(tsv);
}

static void check_auxiliary(const char *directory, fusion_ime_settings settings) {
    const size_t path_size = strlen(directory) + sizeof("/auxiliary-source.tsv");
    char *source = malloc(path_size), *destination = malloc(path_size);
    assert(source && destination);
    assert(snprintf(source, path_size, "%s/auxiliary-source.tsv", directory) > 0);
    assert(snprintf(destination, path_size, "%s/aux_xiaohe.tsv", directory) > 0);
    FILE *file = NULL;
#ifdef _MSC_VER
    assert(fopen_s(&file, source, "wb") == 0);
#else
    file = fopen(source, "wb");
    assert(file);
#endif
    for (uint32_t c = 0x4e00; c < 0x4e00 + 2000; ++c) {
        const uint8_t row[] = {(uint8_t)(0xe0 | (c >> 12)), (uint8_t)(0x80 | ((c >> 6) & 63)),
            (uint8_t)(0x80 | (c & 63)), '\t', 'a', 'a', '\n'};
        assert(fwrite(row, 1, sizeof(row), file) == sizeof(row));
    }
    assert(fputs("\xe5\x92\xac\tjk\nbad\n", file) >= 0);
    assert(fclose(file) == 0);

    fusion_ime_engine engine = 0;
    fusion_ime_aux_source effective = FUSION_IME_AUX_OFF;
    fusion_ime_aux_import_report report;
    settings.pinyin_flags |= FUSION_IME_ENABLE_AUXILIARY;
    settings.abi_version = 12;
    CHECK(fusion_ime_engine_create(&settings, &engine));
    CHECK(fusion_ime_engine_aux_source(engine, &effective));
    assert(effective == FUSION_IME_AUX_RADICAL);
    CHECK(fusion_ime_engine_attach_directory(engine, utf8(directory)));

    settings.abi_version = FUSION_IME_ABI_VERSION;
    settings.pinyin_flags |= FUSION_IME_AUXILIARY_XIAOHE;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    assert(fusion_ime_engine_load_aux(engine, utf8(destination)) == FUSION_IME_IO_ERROR);
    CHECK(fusion_ime_engine_aux_source(engine, &effective));
    assert(effective == FUSION_IME_AUX_RADICAL_FALLBACK);
    CHECK(fusion_ime_engine_import_aux_report(engine, utf8(source), utf8(destination), &report));
    assert(report.error == FUSION_IME_AUX_IMPORT_OK && report.format == FUSION_IME_AUX_FORMAT_TWO_COLUMN);
    assert(report.characters == 2000 && report.malformed == 1 && report.first_line == 2002);
    assert(report.first_summary_len == 3 && memcmp(report.first_summary, "bad", 3) == 0);
    CHECK(fusion_ime_engine_aux_source(engine, &effective));
    assert(effective == FUSION_IME_AUX_XIAOHE);
    fusion_ime_session session = 0;
    size_t note_len = 0;
    uint8_t note[FUSION_IME_SHAPE_NOTE_MAX_BYTES];
    CHECK(fusion_ime_session_create(engine, &session));
    fusion_ime_session_view view = type_keys(session, "yao[j");
    const size_t index = find_candidate(session, view.candidate_count, "\xe5\x92\xac", 5);
    assert(!(settings.pinyin_flags & FUSION_IME_SHOW_SHAPE_CODES));
    CHECK(fusion_ime_session_candidate_note(session, index, NULL, 0, &note_len));
    assert(note_len == 0);
    settings.pinyin_flags |= FUSION_IME_SHOW_SHAPE_CODES;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_session_candidate_note(session, index, note, sizeof(note), &note_len));
    assert(note_len == 5 && memcmp(note, "aa/jk", note_len) == 0);
    CHECK(fusion_ime_session_destroy(session));

    fusion_ime_result result = 0;
    fusion_ime_candidate candidate;
    const fusion_ime_utf8 empty = {NULL, 0};
    CHECK(fusion_ime_engine_query(engine, utf8("yao[jk"), empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
    CHECK(fusion_ime_result_candidate(result, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(equal_text(candidate.text, "\xe5\x92\xac"));
    CHECK(fusion_ime_result_release(result));
    assert(remove(source) == 0);
    CHECK(fusion_ime_engine_import_aux_report(engine, utf8(source), utf8(destination), &report));
    assert(report.error == FUSION_IME_AUX_IMPORT_READ);
    CHECK(fusion_ime_engine_aux_source(engine, &effective));
    assert(effective == FUSION_IME_AUX_XIAOHE);
    CHECK(fusion_ime_engine_load_aux(engine, empty));
    CHECK(fusion_ime_engine_aux_source(engine, &effective));
    assert(effective == FUSION_IME_AUX_RADICAL_FALLBACK);
    CHECK(fusion_ime_engine_load_aux(engine, utf8(destination)));
    CHECK(fusion_ime_engine_aux_source(engine, &effective));
    assert(effective == FUSION_IME_AUX_XIAOHE);
    CHECK(fusion_ime_engine_destroy(engine));
    assert(remove(destination) == 0);
    free(source);
    free(destination);
}

static void check_memory_sync(const char *directory, fusion_ime_settings settings) {
    fusion_ime_engine writer = 0, reader = 0;
    fusion_ime_sync_status status;
    fusion_ime_result result = 0;
    const fusion_ime_utf8 empty = {NULL, 0};
    const fusion_ime_utf8 keys = utf8("you");
    const size_t size = strlen(directory) + sizeof("/sync-writer.log");
    char *path = malloc(size);
    assert(path != NULL);
    CHECK(fusion_ime_engine_create(&settings, &writer));
    settings.abi_version = 13;
    CHECK(fusion_ime_engine_create(&settings, &reader));
    CHECK(fusion_ime_engine_sync_status(writer, &status));
    assert(!status.enabled && status.last_success_unix_ms == 0);
    CHECK(fusion_ime_engine_set_sync_folder(writer, utf8(directory), &status));
    assert(status.enabled && status.last_error == FUSION_IME_SYNC_MEMORY_FILE_REQUIRED);
    assert(fusion_ime_engine_sync_status(writer, NULL) == FUSION_IME_NULL_POINTER);
    assert(fusion_ime_engine_sync_now(0, &status) == FUSION_IME_INVALID_HANDLE);
    int written = snprintf(path, size, "%s/sync-writer.log", directory);
    assert(written > 0 && (size_t)written < size);
    CHECK(fusion_ime_engine_set_memory_file(writer, utf8(path)));
    CHECK(fusion_ime_engine_attach_directory(writer, utf8(directory)));
    CHECK(fusion_ime_engine_query(writer, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
    CHECK(fusion_ime_engine_record_selection(writer, result, FUSION_IME_LIST_ENGLISH, 0, keys, 1));
    CHECK(fusion_ime_result_release(result));
    CHECK(fusion_ime_engine_sync_now(writer, &status));
    assert(status.last_error == FUSION_IME_SYNC_NONE && status.last_success_unix_ms > 0);
    written = snprintf(path, size, "%s/sync-reader.log", directory);
    assert(written > 0 && (size_t)written < size);
    CHECK(fusion_ime_engine_set_memory_file(reader, utf8(path)));
    CHECK(fusion_ime_engine_set_incognito(reader, 1));
    CHECK(fusion_ime_engine_set_sync_folder(reader, utf8(directory), &status));
    assert(status.enabled && status.devices == 1 && status.last_error == FUSION_IME_SYNC_NONE);
    fusion_ime_memory_status memory;
    CHECK(fusion_ime_engine_memory_status(reader, &memory));
    assert(memory.entries == 1);
    CHECK(fusion_ime_engine_delete_sync_file(writer));
    CHECK(fusion_ime_engine_sync_now(writer, &status));
    assert(status.publishing_paused && status.last_error == FUSION_IME_SYNC_NONE);
    CHECK(fusion_ime_engine_sync_now(reader, &status));
    assert(status.devices == 0);
    CHECK(fusion_ime_engine_set_sync_folder(writer, empty, &status));
    assert(!status.enabled);
    CHECK(fusion_ime_engine_destroy(writer));
    CHECK(fusion_ime_engine_destroy(reader));
    free(path);
}

int main(int argc, char **argv) {
    fusion_ime_settings settings;
    fusion_ime_engine engine = 0;
    fusion_ime_result result = 0, next = 0;
    fusion_ime_string explanation = 0;
    fusion_ime_utf8 version, json;
    fusion_ime_candidate candidate;
    fusion_ime_prediction prediction;
    size_t count = 0;
    const fusion_ime_utf8 keys = utf8("zhongguo");
    const fusion_ime_utf8 empty = {NULL, 0};
    const uint8_t china[] = {0xe4, 0xb8, 0xad, 0xe5, 0x9b, 0xbd};
    fusion_ime_prediction_query query = {utf8("thank"), empty, 5, FUSION_IME_LANGUAGE_ENGLISH, 0};

    assert(argc == 2);
    CHECK(fusion_ime_version_utf8(&version));
    assert(strlen(fusion_ime_version()) == version.len);
    assert(memcmp(fusion_ime_version(), version.data, version.len) == 0);
    CHECK(fusion_ime_settings_default((uint32_t)sizeof(settings), &settings));
    assert(settings.abi_version == FUSION_IME_ABI_VERSION);
    assert(settings.candidate_size == sizeof(candidate));
    assert(settings.punctuation_mode == FUSION_IME_PUNCT_FOLLOW_LANGUAGE);
    assert(settings.prediction_flags == FUSION_IME_PREDICT_LONG_WORD);
    assert(settings.paging_flags == (FUSION_IME_PAGING_ARROWS | FUSION_IME_PAGING_BRACKETS));
    check_paging(settings);
    CHECK(fusion_ime_engine_create(&settings, &engine));
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    check_punctuation(engine, settings);
    CHECK(fusion_ime_engine_attach_directory(engine, utf8(argv[1])));
    assert(settings.pinyin_flags & FUSION_IME_ENABLE_AUTOCORRECT);
    const fusion_ime_utf8 typo = utf8("zhognguo");
    CHECK(fusion_ime_engine_query(engine, typo, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
    CHECK(fusion_ime_result_candidate(result, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.source == FUSION_IME_SOURCE_AUTOCORRECT);
    assert(candidate.covered_keys == typo.len);
    assert(candidate.reading.len == strlen("zhong guo"));
    assert(memcmp(candidate.reading.data, "zhong guo", candidate.reading.len) == 0);
    CHECK(fusion_ime_result_release(result));
    settings.pinyin_flags &= ~FUSION_IME_ENABLE_AUTOCORRECT;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_engine_query(engine, typo, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
    CHECK(fusion_ime_result_candidate(result, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.source != FUSION_IME_SOURCE_AUTOCORRECT);
    CHECK(fusion_ime_result_release(result));
    settings.pinyin_flags |= FUSION_IME_ENABLE_AUTOCORRECT;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_engine_query(engine, utf8("zhongguohe"), empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
    CHECK(fusion_ime_result_candidate(result, FUSION_IME_LIST_CHINESE, 0, &candidate));
    assert(candidate.covered_keys == keys.len);
    assert(candidate.text.len == sizeof(china));
    assert(memcmp(candidate.text.data, china, sizeof(china)) == 0);
    CHECK(fusion_ime_engine_query(engine, utf8("he"), empty, candidate.text, 9, FUSION_IME_LANGUAGE_AUTO, &next));
    CHECK(fusion_ime_result_candidate(next, FUSION_IME_LIST_JAPANESE, 0, &candidate));
    assert(candidate.covered_keys == 2);
    CHECK(fusion_ime_result_release(next));
    CHECK(fusion_ime_result_release(result));
    CHECK(fusion_ime_engine_query(engine, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &result));
    CHECK(fusion_ime_result_count(result, FUSION_IME_LIST_FINAL, &count));
    assert(count > 0 && count <= 9);
    CHECK(fusion_ime_result_candidate(result, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.language == FUSION_IME_LANGUAGE_CHINESE);
    assert(candidate.source == FUSION_IME_SOURCE_DICTIONARY);
    assert(candidate.covered_keys == keys.len);
    assert(candidate.text.len == sizeof(china));
    assert(memcmp(candidate.text.data, china, sizeof(china)) == 0);
    CHECK(fusion_ime_result_explain(result, &explanation, &json));
    assert(json.len > 2 && json.data[0] == '{' && json.data[json.len - 1] == '}');
    CHECK(fusion_ime_engine_record_selection(engine, result, FUSION_IME_LIST_ENGLISH, 0, keys, 1));
    CHECK(fusion_ime_result_release(result));
    CHECK(fusion_ime_engine_query(engine, keys, empty, empty, 9, FUSION_IME_LANGUAGE_AUTO, &next));
    CHECK(fusion_ime_result_candidate(next, FUSION_IME_LIST_FINAL, 0, &candidate));
    assert(candidate.language == FUSION_IME_LANGUAGE_ENGLISH);
    CHECK(fusion_ime_engine_predict(engine, &query, &result));
    CHECK(fusion_ime_prediction_count(result, &count));
    assert(count == 0);
    CHECK(fusion_ime_result_release(result));
    settings.prediction_flags |= FUSION_IME_PREDICT_AFTER_COMMIT;
    CHECK(fusion_ime_engine_update_settings(engine, &settings));
    CHECK(fusion_ime_engine_record_prediction(engine, &query, utf8("you"), FUSION_IME_LANGUAGE_ENGLISH));
    query.private_input = 1;
    CHECK(fusion_ime_engine_predict(engine, &query, &result));
    CHECK(fusion_ime_prediction_count(result, &count));
    assert(count == 0);
    CHECK(fusion_ime_result_release(result));
    query.private_input = 0;
    CHECK(fusion_ime_engine_predict(engine, &query, &result));
    CHECK(fusion_ime_prediction_count(result, &count));
    assert(count == 1);
    CHECK(fusion_ime_prediction_candidate(result, 0, &prediction));
    assert(prediction.language == FUSION_IME_LANGUAGE_ENGLISH);
    assert(prediction.corpus_count == 30);
    assert(prediction.bigram_probability == 1.0f && prediction.memory_boost > 0.0f);
    CHECK(fusion_ime_engine_attach_bytes(engine, NULL, 0));
    CHECK(fusion_ime_engine_destroy(engine));
    assert(prediction.text.len == 3 && memcmp(prediction.text.data, "you", 3) == 0);
    CHECK(fusion_ime_result_release(result));
    assert(candidate.text.len == keys.len);
    assert(memcmp(candidate.text.data, keys.data, keys.len) == 0);
    CHECK(fusion_ime_result_release(next));
    CHECK(fusion_ime_string_release(explanation));
    assert(fusion_ime_engine_destroy(engine) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_result_release(next) == FUSION_IME_INVALID_HANDLE);
    assert(fusion_ime_string_release(explanation) == FUSION_IME_INVALID_HANDLE);
    size_t directory_size = strlen(argv[1]) + sizeof("/session");
    char *session_directory = malloc(directory_size);
    assert(session_directory != NULL);
    int written = snprintf(session_directory, directory_size, "%s/session", argv[1]);
    assert(written > 0 && (size_t)written < directory_size);
    check_language_switches(session_directory, settings);
    check_session(session_directory, settings);
    check_prediction_session(session_directory, settings);
    check_auxiliary(session_directory, settings);
    check_composition_full(settings);
    check_memory(argv[1], settings);
    check_memory_sync(argv[1], settings);
    free(session_directory);
    puts("fusion-ffi C smoke passed: ABI 6-14 compatibility, sessions, paging keys, memory recovery, auxiliary import, and folder sync");
    return 0;
}
