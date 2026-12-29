mod words;

use suwop_catalog::folding::hiragana;
pub(crate) use suwop_catalog::folding::{fold, same_kana};
use suwop_catalog::search::Term;

/// Longer words are text, so parsing stays bounded for any input.
const LONGEST_WORD: usize = 64;
pub(crate) const MOST_PHRASES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Words,
    Condition,
    Pictured,
    /// "写真" adds nothing beside another phrase.
    Filler,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Phrase {
    term: Term,
    kind: Kind,
}

impl Phrase {
    fn words(text: &str) -> Self {
        Self {
            term: Term {
                text: Some(same_kana(text)),
                ..Term::default()
            },
            kind: Kind::Words,
        }
    }

    fn condition(term: Term) -> Self {
        Self {
            term,
            kind: Kind::Condition,
        }
    }

    fn or_named(mut self, text: &str) -> Self {
        self.term.text = Some(same_kana(text));
        self
    }

    fn pictured(mut self) -> Self {
        self.kind = Kind::Pictured;
        self
    }

    pub(crate) fn album_words(&self) -> Option<&str> {
        matches!(self.kind, Kind::Words | Kind::Pictured)
            .then_some(self.term.text.as_deref())
            .flatten()
    }

    pub(crate) fn include_albums(&mut self, albums: Vec<i64>) {
        self.term.albums = albums;
    }

    pub(crate) fn into_term(self) -> Term {
        self.term
    }
}

pub(crate) fn interpret(query: &str) -> Vec<Phrase> {
    let mut phrases = vec![];
    let mut typed = query.split_whitespace().peekable();
    while let Some(original) = typed.next() {
        let mut word = fold(original);
        if word == "live"
            && let Some(photos) = typed.next_if(|next| is_photos(&fold(next)))
        {
            word.push_str(&fold(photos));
        }
        phrases.append(&mut phrases_of(&word));
    }
    if phrases.iter().any(|phrase| phrase.kind != Kind::Filler) {
        phrases.retain(|phrase| phrase.kind != Kind::Filler);
    } else {
        for phrase in &mut phrases {
            phrase.kind = Kind::Words;
        }
    }
    phrases
}

fn is_photos(word: &str) -> bool {
    matches!(word, "photo" | "photos")
}

fn phrases_of(word: &str) -> Vec<Phrase> {
    if word.chars().count() > LONGEST_WORD {
        vec![Phrase::words(word)]
    } else {
        read(word)
    }
}

fn read(word: &str) -> Vec<Phrase> {
    let (mut phrases, rest) = leading(word);
    if rest.is_empty() {
        return phrases;
    }
    for (at, marker) in rest.match_indices('の') {
        let (trailing, end) = leading(&rest[at + marker.len()..]);
        if at > 0 && !trailing.is_empty() && end.is_empty() {
            phrases.push(Phrase::words(&rest[..at]));
            phrases.extend(trailing);
            return phrases;
        }
    }
    phrases.push(Phrase::words(rest));
    phrases
}

fn leading(word: &str) -> (Vec<Phrase>, &str) {
    let mut phrases = vec![];
    let mut rest = word;
    while let Some((phrase, tail)) = words::read(rest) {
        let Some(next) = after_boundary(tail) else {
            break;
        };
        phrases.push(phrase);
        rest = next;
    }
    (phrases, rest)
}

/// "びでお" is typed before it is converted to "ビデオ".
fn after<'a>(word: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = word.chars();
    name.chars()
        .all(|expected| {
            rest.next()
                .is_some_and(|typed| hiragana(typed) == hiragana(expected))
        })
        .then_some(rest.as_str())
}

/// "動画編集" is one word, while "動画の海" and "お気に入り動画" continue after a boundary.
fn after_boundary(tail: &str) -> Option<&str> {
    if tail.is_empty() {
        return Some(tail);
    }
    after_connector(tail).or_else(|| {
        let (_, rest) = words::read(tail)?;
        after_boundary(rest).map(|_| tail)
    })
}

fn after_connector(tail: &str) -> Option<&str> {
    ["の", "に", "、"]
        .iter()
        .find_map(|word| tail.strip_prefix(word))
}

#[cfg(test)]
mod tests;
