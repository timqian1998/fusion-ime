#pragma once
#include "../../../engine/fusion-ffi/include/fusion_ime.h"

/* Swift does not import macros containing UINT32_C and a bit shift. */
enum {
    fusion_swift_enable_auxiliary = FUSION_IME_ENABLE_AUXILIARY,
    fusion_swift_auxiliary_xiaohe = FUSION_IME_AUXILIARY_XIAOHE,
    fusion_swift_show_shape_codes = FUSION_IME_SHOW_SHAPE_CODES,
    fusion_swift_enable_autocorrect = FUSION_IME_ENABLE_AUTOCORRECT,
    fusion_swift_enable_english = FUSION_IME_ENABLE_ENGLISH,
    fusion_swift_enable_japanese = FUSION_IME_ENABLE_JAPANESE,
    fusion_swift_predict_after_commit = FUSION_IME_PREDICT_AFTER_COMMIT,
    fusion_swift_mod_repeat = FUSION_IME_MOD_REPEAT,
    fusion_swift_paging_arrows = FUSION_IME_PAGING_ARROWS,
    fusion_swift_paging_minus_equal = FUSION_IME_PAGING_MINUS_EQUAL,
    fusion_swift_paging_brackets = FUSION_IME_PAGING_BRACKETS,
};
