//! Character correspondences generated from Unihan and OpenCC.

include!("../../../data/han_variants.rs");

fn lookup(ch: char) -> Option<(char, bool)> {
    let index = HAN_VARIANTS
        .binary_search_by_key(&ch, |&(key, _, _)| key)
        .ok()?;
    let (_, simplified, traditional_only) = HAN_VARIANTS[index];
    Some((simplified, traditional_only))
}

pub(crate) fn traditional_only(ch: char) -> bool {
    lookup(ch).is_some_and(|(_, traditional_only)| traditional_only)
}

pub(crate) fn simplify(ch: char) -> char {
    lookup(ch).map_or(ch, |(simplified, _)| simplified)
}

pub(crate) fn nontraditional_variant(ch: char) -> bool {
    lookup(ch).is_some_and(|(_, traditional_only)| !traditional_only)
}

#[cfg(test)]
mod tests {
    use super::{simplify, traditional_only};

    #[test]
    fn standard_characters_keep_their_own_forms() {
        for ch in "吒垵幺瀵瑙薳阪".chars() {
            assert!(!traditional_only(ch), "{ch}");
            assert_eq!(simplify(ch), ch);
        }
        // kTGH also protects mappings that were only used for simplification.
        assert_eq!(simplify('浜'), '浜');
    }

    #[test]
    fn restricted_standard_characters_still_have_simplified_forms() {
        for (source, target) in [
            ('於', '于'),
            ('釐', '厘'),
            ('麽', '么'),
            ('剋', '克'),
            ('苧', '苎'),
            ('昇', '升'),
            ('陞', '升'),
            ('氾', '泛'),
            ('甦', '苏'),
            ('甯', '宁'),
            ('祕', '秘'),
            ('脩', '修'),
            ('蒐', '搜'),
        ] {
            assert!(traditional_only(source), "{source}");
            assert_eq!(simplify(source), target);
        }
    }

    #[test]
    fn common_traditional_characters_still_have_simplified_forms() {
        for (traditional, simplified) in "們為國說學這時會個來"
            .chars()
            .zip("们为国说学这时会个来".chars())
        {
            assert!(traditional_only(traditional), "{traditional}");
            assert_eq!(simplify(traditional), simplified);
        }
    }
}
