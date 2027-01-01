mod dates;
pub(crate) mod names;
mod stars;
mod words;

use chrono::NaiveDate;
use suwop_repository::folding::hiragana;
pub(crate) use suwop_repository::folding::{fold, same_kana};
use suwop_repository::search::Term;

/// Longer words are text, so parsing stays bounded for any input.
const LONGEST_WORD: usize = 64;
pub(crate) const MOST_PHRASES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Words,
    Condition,
    Pictured,
    /// Nothing that a picture shows, but an album can be called so.
    Named,
    /// "写真" adds nothing beside another phrase.
    Filler,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Phrase {
    text: String,
    term: Term,
    kind: Kind,
}

impl Phrase {
    fn words(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            term: Term {
                text: Some(same_kana(text)),
                contents: true,
                ..Term::default()
            },
            kind: Kind::Words,
        }
    }

    fn condition(term: Term) -> Self {
        Self {
            text: String::new(),
            term,
            kind: Kind::Condition,
        }
    }

    /// Whatever the word would find without a meaning of its own.
    fn or_searched(mut self, text: &str) -> Self {
        self.term.contents = true;
        self.kind = Kind::Named;
        self.or_named(text)
    }

    fn or_named(mut self, text: &str) -> Self {
        text.clone_into(&mut self.text);
        self.term.text = Some(same_kana(text));
        self
    }

    fn or_written(mut self, text: &str) -> Self {
        self.term.whole_numbers = true;
        self.or_named(text)
    }

    fn pictured(mut self) -> Self {
        self.kind = Kind::Pictured;
        self
    }

    pub(crate) fn album_words(&self) -> Option<&str> {
        matches!(self.kind, Kind::Words | Kind::Pictured | Kind::Named)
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

pub(crate) fn interpret(query: &str, today: Option<NaiveDate>) -> Vec<Phrase> {
    let mut phrases = vec![];
    let between = |c: char| c.is_whitespace() || c.is_control();
    let mut typed = query
        .split(between)
        .filter(|word| !word.is_empty())
        .peekable();
    while let Some(original) = typed.next() {
        let mut word = fold(original);
        if word == "live"
            && let Some(photos) = typed.next_if(|next| is_photos(&fold(next)))
        {
            word.push_str(&fold(photos));
        }
        phrases.append(&mut phrases_of(&word, today));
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

/// Whether a search for this name also finds the name itself, and not only what it stands for,
/// like the videos that "動画" stands for.
pub(crate) fn finds_the_name(name: &str, today: Option<NaiveDate>) -> bool {
    interpret(name, today)
        .iter()
        .all(|phrase| phrase.term.text.is_some())
}

fn is_photos(word: &str) -> bool {
    matches!(word, "photo" | "photos")
}

fn phrases_of(word: &str, today: Option<NaiveDate>) -> Vec<Phrase> {
    if word.chars().count() > LONGEST_WORD {
        vec![Phrase::words(word)]
    } else {
        read(word, today)
    }
}

pub(crate) fn day(value: i32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(
        value / 10000,
        u32::try_from(value / 100 % 100).ok()?,
        u32::try_from(value % 100).ok()?,
    )
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Content {
    pub(crate) text: String,
    pub(crate) terms: Vec<Term>,
}

/// "夏の海" is about "海", and "夏" alone is about "夏".
fn subject(phrases: &[Phrase], describes: impl Fn(&Phrase) -> bool) -> Kind {
    if phrases
        .iter()
        .any(|phrase| phrase.kind == Kind::Words && describes(phrase))
    {
        Kind::Words
    } else {
        Kind::Pictured
    }
}

/// "写真" is searched as a word only while it stands alone, so another phrase widens the search.
pub(crate) fn can_be_narrowed(phrases: &[Phrase]) -> bool {
    phrases.is_empty() || !phrases.iter().all(|phrase| words::is_filler(&phrase.text))
}

pub(crate) fn titles(phrases: &[Phrase]) -> Vec<String> {
    let of = |kind| {
        let phrases = phrases.iter().filter(move |phrase| phrase.kind == kind);
        phrases.filter_map(|phrase| phrase.term.text.clone())
    };
    let titles: Vec<_> = of(subject(phrases, |_| true)).collect();
    if titles.is_empty() {
        of(Kind::Named).collect()
    } else {
        titles
    }
}

pub(crate) fn content(phrases: Vec<Phrase>) -> Content {
    let subject = subject(&phrases, |phrase| !is_file_name(&phrase.text));
    let mut content = Content::default();
    for phrase in phrases {
        if phrase.kind == subject && !is_file_name(&phrase.text) {
            if !content.text.is_empty() {
                content.text.push(' ');
            }
            content.text.push_str(&phrase.text);
        } else {
            content.terms.push(phrase.term);
        }
    }
    content
}

fn is_file_name(word: &str) -> bool {
    word.is_ascii()
        && (word.len() < 2
            || word
                .bytes()
                .any(|byte| byte.is_ascii_digit() || matches!(byte, b'_' | b'.')))
}

fn read(word: &str, today: Option<NaiveDate>) -> Vec<Phrase> {
    let (mut phrases, rest) = leading(word, today);
    if rest.is_empty() {
        return phrases;
    }
    for (at, marker) in rest.match_indices('の') {
        let (trailing, end) = leading(&rest[at + marker.len()..], today);
        if at > 0 && !trailing.is_empty() && end.is_empty() {
            phrases.push(Phrase::words(&rest[..at]));
            phrases.extend(trailing);
            return phrases;
        }
    }
    phrases.push(Phrase::words(rest));
    phrases
}

fn leading(word: &str, today: Option<NaiveDate>) -> (Vec<Phrase>, &str) {
    let mut phrases = vec![];
    let mut rest = word;
    while let Some((phrase, tail)) = known(rest, today) {
        let Some(next) = after_boundary(tail, today) else {
            break;
        };
        phrases.push(phrase);
        rest = next;
    }
    (phrases, rest)
}

fn known(word: &str, today: Option<NaiveDate>) -> Option<(Phrase, &str)> {
    dates::read(word, today)
        .or_else(|| stars::read(word))
        .or_else(|| words::read(word))
}

/// "くりすます" is typed before it is converted to "クリスマス".
fn after<'a>(word: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = word.chars();
    name.chars()
        .all(|expected| {
            rest.next()
                .is_some_and(|typed| hiragana(typed) == hiragana(expected))
        })
        .then_some(rest.as_str())
}

/// "夏祭り" is one word, while "夏の海" and "去年夏" continue after a boundary.
fn after_boundary(tail: &str, today: Option<NaiveDate>) -> Option<&str> {
    if tail.is_empty() {
        return Some(tail);
    }
    after_connector(tail).or_else(|| {
        let (_, rest) = known(tail, today)?;
        after_boundary(rest, today).map(|_| tail)
    })
}

/// "夏ごろに撮った写真" continues at "写真", but "夏ののれん" at "のれん".
fn after_connector(tail: &str) -> Option<&str> {
    const ABOUT: [&str; 3] = ["の頃", "頃", "ごろ"];
    const LINKS: [&str; 11] = [
        "に撮影した",
        "に撮った",
        "で撮影した",
        "で撮った",
        "撮影した",
        "撮った",
        "撮影の",
        "撮影",
        "の",
        "に",
        "、",
    ];
    let about = after_any(tail, &ABOUT);
    after_any(about.unwrap_or(tail), &LINKS).or(about)
}

fn after_any<'a>(tail: &'a str, words: &[&str]) -> Option<&'a str> {
    words.iter().find_map(|word| tail.strip_prefix(word))
}

#[cfg(test)]
mod tests;
