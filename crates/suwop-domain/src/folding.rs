const VOICED_MARK: char = '\u{3099}';
const SEMI_VOICED_MARK: char = '\u{309A}';
const KATAKANA_OFFSET: u32 = 0x60;

const WIDE_KATAKANA: &str = "ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";

#[must_use]
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for wide in text.chars().map(narrow_letters_and_wide_kana) {
        let composed = match wide {
            VOICED_MARK => folded.chars().next_back().and_then(voiced),
            SEMI_VOICED_MARK => folded.chars().next_back().and_then(semi_voiced),
            _ => None,
        };
        if let Some(composed) = composed {
            folded.pop();
            folded.push(composed);
        } else {
            folded.push(wide);
        }
    }
    folded.to_lowercase()
}

/// The searched text and the words that are looked up in it are both written this way.
#[must_use]
pub fn same_kana(text: &str) -> String {
    fold(text).chars().map(hiragana).collect()
}

fn narrow_letters_and_wide_kana(character: char) -> char {
    match character {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(character as u32 - 0xFEE0).unwrap_or(character),
        '\u{FF66}'..='\u{FF9D}' => WIDE_KATAKANA
            .chars()
            .nth(character as usize - 0xFF66)
            .unwrap_or(character),
        '\u{FF9E}' => VOICED_MARK,
        '\u{FF9F}' => SEMI_VOICED_MARK,
        _ => character,
    }
}

#[must_use]
pub fn hiragana(character: char) -> char {
    match character {
        '\u{30A1}'..='\u{30F6}' => {
            char::from_u32(character as u32 - KATAKANA_OFFSET).unwrap_or(character)
        }
        _ => character,
    }
}

fn voiced(base: char) -> Option<char> {
    let kana = hiragana(base);
    let code = kana as u32;
    let mark = match kana {
        'う' => return Some(if kana == base { 'ゔ' } else { 'ヴ' }),
        'か'..='ち' => code % 2 == 1,
        'つ' | 'て' | 'と' => true,
        'は'..='ほ' => takes_both_marks(kana),
        _ => false,
    };
    mark.then(|| char::from_u32(base as u32 + 1)).flatten()
}

fn semi_voiced(base: char) -> Option<char> {
    takes_both_marks(hiragana(base))
        .then(|| char::from_u32(base as u32 + 2))
        .flatten()
}

fn takes_both_marks(kana: char) -> bool {
    matches!(kana, 'は' | 'ひ' | 'ふ' | 'へ' | 'ほ')
}
