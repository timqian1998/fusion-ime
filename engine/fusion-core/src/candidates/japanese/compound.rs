use crate::{
    CandidateSource,
    ranking::{is_han, is_kana},
};

use super::Hit;

pub(super) fn prefer_standard(hits: &mut [Hit<'_>]) {
    if !hits.iter().any(|hit| hit.aligned) {
        return;
    }
    // Process shorter spellings first so a three-kanji form can move ahead of
    // both its one- and two-kanji alternatives.
    for kanji_count in 2..=3 {
        for i in 0..hits.len() {
            let standard = &hits[i];
            if !standard.aligned
                || standard.text.chars().filter(|&ch| is_han(ch)).count() != kanji_count
            {
                continue;
            }
            let best = hits
                .iter()
                .filter(|other| {
                    other.source == CandidateSource::MixedReading
                        && other.rank.2 == standard.rank.2
                        && other.rank <= standard.rank
                        // Corpus evidence also identifies established kana
                        // spellings such as 見つける and 出かける.
                        && other.rank.0 == standard.rank.0
                        && (standard.rank.0 || other.rank.1 == standard.rank.1)
                        && other.reading == standard.reading
                        && other.text != standard.text
                        && kana_spelling(standard.text, other.text)
                })
                .map(|other| other.rank)
                .min();
            if let Some(mut rank) = best {
                rank.1 -= 1;
                hits[i].rank = rank;
            }
        }
    }
}

fn kana_spelling(mut standard: &str, mut alternate: &str) -> bool {
    while let Some(character) = standard.chars().next() {
        if let Some(tail) = alternate.strip_prefix(character) {
            standard = &standard[character.len_utf8()..];
            alternate = tail;
            continue;
        }
        if !is_han(character) {
            return false;
        }
        let mut chars = alternate.char_indices().peekable();
        while chars.next_if(|&(_, ch)| is_kana(ch)).is_some() {
            let end = chars.peek().map_or(alternate.len(), |&(end, _)| end);
            if kana_spelling(&standard[character.len_utf8()..], &alternate[end..]) {
                return true;
            }
        }
        return false;
    }
    alternate.is_empty()
}

#[cfg(test)]
mod tests {
    use super::kana_spelling;

    #[test]
    fn kana_alternatives_preserve_the_rest_of_the_spelling() {
        assert!(kana_spelling("差し込む", "差しこむ"));
        assert!(kana_spelling("思い出した", "思いだした"));
        assert!(kana_spelling("受け取る", "うけ取る"));
        assert!(!kana_spelling("差し込む", "刺しこむ"));
        assert!(!kana_spelling("立ち会った", "立ちあう"));
    }
}
