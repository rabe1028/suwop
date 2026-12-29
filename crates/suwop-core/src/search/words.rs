use super::{Kind, Phrase, after};
use suwop_catalog::{model::Provider, search::Term};

const FAVORITE: u8 = 1;
const VIDEO: u8 = 2;
const LIVE: u8 = 4;
const RAW: u8 = 8;

/// A word that is a prefix of another follows it.
const MEDIA: [(&str, u8); 15] = [
    ("お気に入り", FAVORITE),
    ("favorites", FAVORITE),
    ("favorite", FAVORITE),
    ("ライブフォト", LIVE),
    ("ライブ写真", LIVE),
    ("livephotos", LIVE),
    ("livephoto", LIVE),
    ("動画", VIDEO),
    ("ビデオ", VIDEO),
    ("ムービー", VIDEO),
    ("videos", VIDEO),
    ("video", VIDEO),
    ("movies", VIDEO),
    ("movie", VIDEO),
    ("raw", RAW),
];

const STORAGE: [(&str, Provider); 4] = [
    ("icloud", Provider::Apple),
    ("apple", Provider::Apple),
    ("immich", Provider::Immich),
    ("amazon", Provider::Amazon),
];

const FILLERS: [&str; 9] = [
    "写真",
    "画像",
    "フォト",
    "photos",
    "photo",
    "pictures",
    "picture",
    "images",
    "image",
];

pub(super) fn read(word: &str) -> Option<(Phrase, &str)> {
    media(word)
        .or_else(|| storage(word))
        .or_else(|| filler(word))
}

fn media(word: &str) -> Option<(Phrase, &str)> {
    MEDIA.iter().find_map(|(name, flags)| {
        let rest = after(word, name)?;
        let term = Term {
            flags: *flags,
            ..Term::default()
        };
        Some((Phrase::condition(term), rest))
    })
}

fn storage(word: &str) -> Option<(Phrase, &str)> {
    STORAGE.iter().find_map(|(name, provider)| {
        let rest = after(word, name)?;
        let term = Term {
            provider: Some(*provider),
            ..Term::default()
        };
        let phrase = Phrase::condition(term).or_named(name);
        let is_also_a_fruit = *name == "apple";
        Some((
            if is_also_a_fruit {
                phrase.pictured()
            } else {
                phrase
            },
            rest,
        ))
    })
}

fn filler(word: &str) -> Option<(Phrase, &str)> {
    FILLERS.iter().find_map(|name| {
        let rest = after(word, name)?;
        let mut phrase = Phrase::words(name);
        phrase.kind = Kind::Filler;
        Some((phrase, rest))
    })
}
