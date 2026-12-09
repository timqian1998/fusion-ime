#define _POSIX_C_SOURCE 200809L
#include "fusion_ime.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { WARMUP = 10, ROUNDS = 50, MAX_EVENTS = 24 };

static fusion_ime_utf8 utf8(const char *text) {
    fusion_ime_utf8 view = {(const uint8_t *)text, strlen(text)};
    return view;
}

static void check(fusion_ime_status status) {
    if (status != FUSION_IME_OK) {
        fprintf(stderr, "fusion-ffi returned %d\n", (int)status);
        exit(EXIT_FAILURE);
    }
}

static double now_ms(void) {
    struct timespec value;
    if (clock_gettime(CLOCK_MONOTONIC, &value) != 0) {
        perror("clock_gettime");
        exit(EXIT_FAILURE);
    }
    return (double)value.tv_sec * 1000.0 + (double)value.tv_nsec / 1000000.0;
}

static int compare(const void *a, const void *b) {
    double left = *(const double *)a;
    double right = *(const double *)b;
    return (left > right) - (left < right);
}

static void statistics(const char *label, double *samples, size_t count) {
    qsort(samples, count, sizeof(*samples), compare);
    printf("%-22s %4zu keys  P50 %8.3f ms  P95 %8.3f ms\n",
        label, count, samples[(count + 1) / 2 - 1], samples[(count * 95 + 99) / 100 - 1]);
}

static size_t replay(fusion_ime_session session, const char *keys,
        const fusion_ime_key_event *tail, size_t tail_count, double *samples) {
    size_t letters = strlen(keys);
    size_t count = letters + tail_count;
    if (count > MAX_EVENTS) {
        exit(EXIT_FAILURE);
    }
    fusion_ime_session_view view;
    fusion_ime_utf8 before = utf8("");
    for (int round = 0; round < WARMUP + ROUNDS; ++round) {
        check(fusion_ime_session_clear(session, &view));
        for (size_t i = 0; i < count; ++i) {
            fusion_ime_key_event event = {FUSION_IME_KEY_CHARACTER, 0, 0};
            if (i < letters) {
                event.character = (uint8_t)keys[i];
            } else {
                event = tail[i - letters];
            }
            double start = now_ms();
            fusion_ime_status status = fusion_ime_session_key(session, event, before, 0, &view);
            double elapsed = now_ms() - start;
            check(status);
            if (!view.handled) {
                fprintf(stderr, "Replay %s passed key %zu through\n", keys, i);
                exit(EXIT_FAILURE);
            }
            if (round >= WARMUP) {
                samples[(size_t)(round - WARMUP) * count + i] = elapsed;
            }
        }
    }
    return count * ROUNDS;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "Usage: session_bench DICTIONARY_DIRECTORY\n");
        return EXIT_FAILURE;
    }
    fusion_ime_settings settings;
    fusion_ime_engine engine;
    fusion_ime_session session;
    check(fusion_ime_settings_default((uint32_t)sizeof(settings), &settings));
    check(fusion_ime_engine_create(&settings, &engine));
    check(fusion_ime_engine_attach_directory(engine, utf8(argv[1])));
    check(fusion_ime_session_create(engine, &session));

    const char *keys[] = {"zhongguo", "zhognguo", "computer", "tsunami", "zhongguodezhongguode", "jpgz"};
    enum { CASES = sizeof(keys) / sizeof(keys[0]) };
    const fusion_ime_key_event space[] = {{FUSION_IME_KEY_CHARACTER, ' ', 0}};
    const fusion_ime_key_event paging[] = {
        {FUSION_IME_KEY_PAGE_DOWN, 0, 0}, {FUSION_IME_KEY_LEFT, 0, 0}, {FUSION_IME_KEY_TAB, 0, 0}
    };
    double samples[CASES * ROUNDS * MAX_EVENTS];
    size_t total = 0;
    for (size_t i = 0; i < CASES; ++i) {
        const fusion_ime_key_event *tail = space;
        size_t tail_count = sizeof(space) / sizeof(space[0]);
        if (i == CASES - 1) {
            settings.input_mode = FUSION_IME_INPUT_SHUANGPIN;
            settings.shuangpin_scheme = utf8("xiaohe");
            check(fusion_ime_engine_update_settings(engine, &settings));
            tail = paging;
            tail_count = sizeof(paging) / sizeof(paging[0]);
        }
        size_t count = replay(session, keys[i], tail, tail_count, samples + total);
        statistics(keys[i], samples + total, count);
        total += count;
    }
    statistics("all", samples, total);
    check(fusion_ime_session_destroy(session));
    check(fusion_ime_engine_destroy(engine));
    return EXIT_SUCCESS;
}
