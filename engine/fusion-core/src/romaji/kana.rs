const SCRIPT_OFFSET: i32 = 'ア' as i32 - 'あ' as i32;
const VOICED_WA: &[(char, char)] = &[('わ', 'ヷ'), ('ゐ', 'ヸ'), ('ゑ', 'ヹ'), ('を', 'ヺ')];
const DAKUTEN: char = '\u{3099}';

/// Converts full-width hiragana to katakana, preserving other characters.
pub fn hiragana_to_katakana(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(kana) = chars.next() {
        if chars.peek() == Some(&DAKUTEN)
            && let Some(&(_, katakana)) = VOICED_WA.iter().find(|&&(base, _)| base == kana)
        {
            result.push(katakana);
            chars.next();
        } else {
            result.push(match kana {
                'ぁ'..='ゖ' | 'ゝ'..='ゞ' => shift(kana, SCRIPT_OFFSET),
                _ => kana,
            });
        }
    }
    result
}

/// Converts full-width katakana to hiragana, preserving other characters.
pub fn katakana_to_hiragana(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for kana in text.chars() {
        match kana {
            'ァ'..='ヶ' | 'ヽ'..='ヾ' => result.push(shift(kana, -SCRIPT_OFFSET)),
            'ヷ'..='ヺ' => {
                result.push(VOICED_WA[(kana as u32 - 'ヷ' as u32) as usize].0);
                result.push(DAKUTEN);
            }
            _ => result.push(kana),
        }
    }
    result
}

fn shift(kana: char, offset: i32) -> char {
    char::from_u32((kana as u32).wrapping_add_signed(offset)).expect("paired kana code point")
}

/// Folds long-vowel spellings in a kana reading to a common hiragana key.
pub fn loose_key(kana: &str) -> String {
    let kana = katakana_to_hiragana(kana);
    let mut key = String::with_capacity(kana.len());
    let mut previous_vowel = None;
    for character in kana.chars() {
        match (previous_vowel, character) {
            (_, 'ー') | (Some('お'), 'う') | (Some('え'), 'い') => continue,
            (Some(previous), 'あ' | 'い' | 'う' | 'え' | 'お') if previous == character => {
                continue;
            }
            _ => {}
        }
        key.push(character);
        if !matches!(character, DAKUTEN | '\u{309a}') {
            previous_vowel = mora_vowel(character);
        }
    }
    key
}

fn mora_vowel(kana: char) -> Option<char> {
    Some(match kana {
        'ぁ' | 'あ' | 'か' | 'が' | 'さ' | 'ざ' | 'た' | 'だ' | 'な' | 'は' | 'ば' | 'ぱ'
        | 'ま' | 'ゃ' | 'や' | 'ら' | 'ゎ' | 'わ' | 'ゕ' => 'あ',
        'ぃ' | 'い' | 'き' | 'ぎ' | 'し' | 'じ' | 'ち' | 'ぢ' | 'に' | 'ひ' | 'び' | 'ぴ'
        | 'み' | 'り' | 'ゐ' => 'い',
        'ぅ' | 'う' | 'く' | 'ぐ' | 'す' | 'ず' | 'つ' | 'づ' | 'ぬ' | 'ふ' | 'ぶ' | 'ぷ'
        | 'む' | 'ゅ' | 'ゆ' | 'る' | 'ゔ' => 'う',
        'ぇ' | 'え' | 'け' | 'げ' | 'せ' | 'ぜ' | 'て' | 'で' | 'ね' | 'へ' | 'べ' | 'ぺ'
        | 'め' | 'れ' | 'ゑ' | 'ゖ' => 'え',
        'ぉ' | 'お' | 'こ' | 'ご' | 'そ' | 'ぞ' | 'と' | 'ど' | 'の' | 'ほ' | 'ぼ' | 'ぽ'
        | 'も' | 'ょ' | 'よ' | 'ろ' | 'を' => 'お',
        _ => return None,
    })
}
