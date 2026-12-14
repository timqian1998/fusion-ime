use std::{
    mem::{offset_of, size_of},
    ptr,
};

use fusion_core::{
    ChineseScript, FuzzyPair, InputMode, LanguageOptions, PagingKeys, Settings,
    auxiliary::Scheme,
    pinyin::{self, AuxiliaryOptions, PinyinOptions},
    prediction::{DEFAULT_LONG_WORD_MIN_FREQUENCY_PPB, PredictionSettings},
    punctuation::PunctuationMode,
    ranking::{ForeignTieBreak, RankingConfig},
};

use super::{CandidateView, Status, Utf8, check_pointer};

const ABI_VERSION: u32 = 15;
const FIRST_COMPATIBLE_ABI: u32 = 6;
const ALL_LANGUAGES: u32 = 0b111;
const EXPAND_RETROFLEX: u32 = 1;
const ENABLE_AUXILIARY: u32 = 2;
const ENABLE_AUTOCORRECT: u32 = 4;
const AUXILIARY_XIAOHE: u32 = 8;
const SHOW_SHAPE_CODES: u32 = 16;
const PREDICT_AFTER_COMMIT: u32 = 1;
const PREDICT_LONG_WORD: u32 = 2;
const PAGING_ARROWS: u32 = 1;
const PAGING_MINUS_EQUAL: u32 = 2;
const PAGING_BRACKETS: u32 = 4;
const ALL_PAGING_KEYS: u32 = PAGING_ARROWS | PAGING_MINUS_EQUAL | PAGING_BRACKETS;
const FUZZY_PAIRS: [FuzzyPair; 19] = [
    FuzzyPair::ZZh,
    FuzzyPair::CCh,
    FuzzyPair::SSh,
    FuzzyPair::NL,
    FuzzyPair::HF,
    FuzzyPair::RL,
    FuzzyPair::AnAng,
    FuzzyPair::EnEng,
    FuzzyPair::InIng,
    FuzzyPair::IanIang,
    FuzzyPair::UanUang,
    FuzzyPair::FaHua,
    FuzzyPair::FanHuan,
    FuzzyPair::FangHuang,
    FuzzyPair::FeiHui,
    FuzzyPair::FenHun,
    FuzzyPair::FengHong,
    FuzzyPair::FoHuo,
    FuzzyPair::FuHu,
];

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AbiSettings {
    pub struct_size: u32,
    pub abi_version: u32,
    pub input_mode: u32,
    pub languages: u32,
    pub fuzzy_pairs: u32,
    pub pinyin_flags: u32,
    pub auxiliary_guide: u32,
    pub foreign_tie_break: u32,
    pub shuangpin_scheme: Utf8,
    pub punctuation_mode: u32,
    pub prediction_flags: u32,
    pub long_word_min_frequency_ppb: u32,
    pub candidate_size: usize,
    pub paging_flags: u32,
}

impl AbiSettings {
    pub const SIZE: u32 = size_of::<Self>() as u32;
    pub(super) const LEGACY_SIZE: u32 = offset_of!(Self, paging_flags) as u32;

    pub fn defaults() -> Self {
        Self {
            struct_size: Self::SIZE,
            abi_version: ABI_VERSION,
            input_mode: 0,
            languages: ALL_LANGUAGES,
            fuzzy_pairs: 0,
            pinyin_flags: EXPAND_RETROFLEX | ENABLE_AUTOCORRECT,
            auxiliary_guide: u32::from(b'['),
            foreign_tie_break: 0,
            shuangpin_scheme: Utf8::default(),
            punctuation_mode: 0,
            prediction_flags: PREDICT_LONG_WORD,
            long_word_min_frequency_ppb: DEFAULT_LONG_WORD_MIN_FREQUENCY_PPB,
            candidate_size: size_of::<CandidateView>(),
            paging_flags: PAGING_ARROWS | PAGING_BRACKETS,
        }
    }

    // The caller provides an aligned output buffer with at least out_size bytes.
    pub(super) unsafe fn write_default(out_size: u32, out: *mut Self) -> Result<(), Status> {
        check_pointer(out)?;
        let mut abi = Self::defaults();
        if out_size >= Self::SIZE {
            // SAFETY: The caller has space for all current fields.
            unsafe { out.write(abi) };
        } else if out_size >= Self::LEGACY_SIZE {
            abi.struct_size = Self::LEGACY_SIZE;
            abi.abi_version = 14;
            // SAFETY: Copy only the ABI 6–14 layout into the smaller buffer.
            unsafe {
                ptr::copy_nonoverlapping(
                    ptr::from_ref(&abi).cast::<u8>(),
                    out.cast::<u8>(),
                    Self::LEGACY_SIZE as usize,
                )
            };
        } else {
            return Err(Status::AbiMismatch);
        }
        Ok(())
    }

    // The caller provides at least the size field, then the storage it declares.
    pub(super) unsafe fn read(input: *const Self) -> Result<Settings, Status> {
        check_pointer(input)?;
        // SAFETY: struct_size is the first field and is present by contract.
        let supplied_size = unsafe { input.cast::<u32>().read() };
        if supplied_size < Self::LEGACY_SIZE {
            return Err(Status::AbiMismatch);
        }
        let mut abi = Self::defaults();
        // SAFETY: Every compatible layout starts with the same legacy prefix.
        unsafe {
            ptr::copy_nonoverlapping(
                input.cast::<u8>(),
                ptr::from_mut(&mut abi).cast::<u8>(),
                Self::LEGACY_SIZE as usize,
            )
        };
        if !(FIRST_COMPATIBLE_ABI..=ABI_VERSION).contains(&abi.abi_version)
            || abi.candidate_size != size_of::<CandidateView>()
            || abi.abi_version >= 15 && supplied_size < Self::SIZE
        {
            return Err(Status::AbiMismatch);
        }
        if abi.abi_version >= 15 {
            // SAFETY: The caller declares the complete ABI 15 layout.
            abi.paging_flags = unsafe { ptr::addr_of!((*input).paging_flags).read() };
        }
        // SAFETY: The caller retains the scheme bytes for the call.
        let scheme = unsafe { abi.shuangpin_scheme.read()? };
        let input_mode = match abi.input_mode {
            0 if scheme.is_empty() => InputMode::FullPinyin,
            1 if !scheme.is_empty() => InputMode::Shuangpin {
                scheme_id: scheme.to_owned(),
            },
            _ => return Err(Status::InvalidArgument),
        };
        let valid_pinyin_flags = EXPAND_RETROFLEX
            | ENABLE_AUXILIARY
            | ENABLE_AUTOCORRECT
            | if abi.abi_version >= 13 {
                AUXILIARY_XIAOHE | SHOW_SHAPE_CODES
            } else {
                0
            };
        if abi.languages & !ALL_LANGUAGES != 0
            || abi.fuzzy_pairs >> FUZZY_PAIRS.len() != 0
            || abi.pinyin_flags & !valid_pinyin_flags != 0
            || !(0x21..=0x7e).contains(&abi.auxiliary_guide)
            || abi.prediction_flags & !(PREDICT_AFTER_COMMIT | PREDICT_LONG_WORD) != 0
            || abi.paging_flags & !ALL_PAGING_KEYS != 0
            || abi.long_word_min_frequency_ppb > 1_000_000_000
        {
            return Err(Status::InvalidArgument);
        }
        let fuzzy_pairs = FUZZY_PAIRS
            .into_iter()
            .enumerate()
            .filter_map(|(bit, pair)| (abi.fuzzy_pairs & (1 << bit) != 0).then_some(pair))
            .collect();
        let foreign_tie_break = match abi.foreign_tie_break {
            0 => ForeignTieBreak::JapaneseFirst,
            1 => ForeignTieBreak::EnglishFirst,
            _ => return Err(Status::InvalidArgument),
        };
        let punctuation_mode = match abi.punctuation_mode {
            0 => PunctuationMode::FollowLanguage,
            1 => PunctuationMode::AlwaysHalfwidth,
            2 => PunctuationMode::AlwaysFullwidth,
            _ => return Err(Status::InvalidArgument),
        };
        let settings = Settings {
            input_mode,
            fuzzy_pairs,
            languages: LanguageOptions {
                english: abi.languages & 2 != 0,
                japanese: abi.languages & 4 != 0,
            },
            pinyin: PinyinOptions {
                expand_retroflex_initials: abi.pinyin_flags & EXPAND_RETROFLEX != 0,
                auxiliary: AuxiliaryOptions {
                    enabled: abi.pinyin_flags & ENABLE_AUXILIARY != 0,
                    guide: char::from(abi.auxiliary_guide as u8),
                    scheme: if abi.pinyin_flags & AUXILIARY_XIAOHE != 0 {
                        Scheme::Xiaohe
                    } else {
                        Scheme::Radical
                    },
                    show_shape_codes: abi.pinyin_flags & SHOW_SHAPE_CODES != 0,
                },
            },
            ranking: RankingConfig {
                foreign_tie_break,
                ..RankingConfig::default()
            },
            chinese_script: ChineseScript::default(),
            punctuation_mode,
            autocorrect: abi.pinyin_flags & ENABLE_AUTOCORRECT != 0,
            paging_keys: PagingKeys {
                arrows: abi.paging_flags & PAGING_ARROWS != 0,
                minus_equal: abi.paging_flags & PAGING_MINUS_EQUAL != 0,
                brackets: abi.paging_flags & PAGING_BRACKETS != 0,
            },
            prediction: PredictionSettings {
                after_commit: abi.prediction_flags & PREDICT_AFTER_COMMIT != 0,
                long_word: abi.prediction_flags & PREDICT_LONG_WORD != 0,
                long_word_min_frequency_ppb: abi.long_word_min_frequency_ppb,
            },
        };
        pinyin::validate_settings(&settings).map_err(|_| Status::InvalidArgument)?;
        Ok(settings)
    }
}
