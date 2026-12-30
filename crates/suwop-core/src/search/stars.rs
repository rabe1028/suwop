use super::{Phrase, dates::small_number};
use suwop_repository::{metadata::rated, search::Term};

/// "星4以上", "4つ星", "★4" or "★★★★".
pub(super) fn read(word: &str) -> Option<(Phrase, &str)> {
    let (stars, rest) = drawn(word)
        .or_else(|| after_a_star(word))
        .or_else(|| before_a_star(word))
        .filter(|(stars, _)| (1..=5).contains(stars))?;
    let (accepted, rest) = if let Some(rest) = rest.strip_prefix("以上") {
        (stars..=5, rest)
    } else if let Some(rest) = rest.strip_prefix("以下") {
        (1..=stars, rest)
    } else {
        (stars..=stars, rest)
    };
    let term = Term {
        flags: accepted.fold(0, |all, stars| all | rated(stars)),
        ..Term::default()
    };
    let typed = &word[..word.len() - rest.len()];
    Some((Phrase::condition(term).or_searched(typed), rest))
}

fn number(word: &str) -> Option<(u8, &str)> {
    let (value, rest) = small_number(word)?;
    Some((u8::try_from(value).ok()?, rest))
}

/// "★★★☆☆" is three stars, while a single "★" is only a mark in a name.
fn drawn(word: &str) -> Option<(u8, &str)> {
    let rest = word.trim_start_matches('★');
    let count = word[..word.len() - rest.len()].chars().count();
    let end = rest.trim_start_matches('☆');
    let is_drawn = count > 1 || count == 1 && end.len() < rest.len();
    Some((u8::try_from(count).ok().filter(|_| is_drawn)?, end))
}

fn after_a_star(word: &str) -> Option<(u8, &str)> {
    let (stars, rest) = number(word.strip_prefix(['星', '★', '☆'])?)?;
    Some((stars, rest.strip_prefix('つ').unwrap_or(rest)))
}

fn before_a_star(word: &str) -> Option<(u8, &str)> {
    let (stars, rest) = number(word)?;
    Some((stars, rest.strip_prefix("つ星")?))
}
