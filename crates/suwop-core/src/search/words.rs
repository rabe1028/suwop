use super::{Kind, Phrase, after, names::KINDS};
use suwop_repository::{
    metadata::{EDITED, MediaKind},
    model::Provider,
    search::Term,
};

const FAVORITE: i64 = 1;
const VIDEO: i64 = 2;
const LIVE: i64 = 4;
const RAW: i64 = 8;

/// A word that is a prefix of another follows it.
const MEDIA: [(&str, i64); 15] = [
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

type MonthDays = &'static [(i32, i32)];
const YEARLY: [(&str, MonthDays); 30] = [
    ("春休み", &[(320, 407)]),
    ("夏休み", &[(720, 831)]),
    ("冬休み", &[(1224, 1231), (101, 107)]),
    ("春", &[(301, 531)]),
    ("夏", &[(601, 831)]),
    ("秋", &[(901, 1130)]),
    ("冬", &[(1201, 1231), (101, 229)]),
    ("年末年始", &[(1226, 1231), (101, 105)]),
    ("年末", &[(1225, 1231)]),
    ("年始", &[(101, 105)]),
    ("大晦日", &[(1231, 1231)]),
    ("お正月", &[(101, 107)]),
    ("正月", &[(101, 107)]),
    ("元日", &[(101, 101)]),
    ("元旦", &[(101, 101)]),
    ("バレンタインデー", &[(214, 214)]),
    ("バレンタイン", &[(214, 214)]),
    ("ホワイトデー", &[(314, 314)]),
    ("ひな祭り", &[(303, 303)]),
    ("ゴールデンウィーク", &[(429, 506)]),
    ("gw", &[(429, 506)]),
    ("こどもの日", &[(505, 505)]),
    ("子供の日", &[(505, 505)]),
    ("子どもの日", &[(505, 505)]),
    ("七夕", &[(707, 707)]),
    ("お盆", &[(813, 816)]),
    ("ハロウィーン", &[(1031, 1031)]),
    ("ハロウィン", &[(1031, 1031)]),
    ("クリスマスイブ", &[(1224, 1224)]),
    ("クリスマス", &[(1224, 1225)]),
];

pub(super) fn read(word: &str) -> Option<(Phrase, &str)> {
    media(word)
        .or_else(|| kind(word))
        .or_else(|| edited(word))
        .or_else(|| storage(word))
        .or_else(|| yearly(word))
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

/// Immich does not tell these kinds apart, so a photo that is only called one counts as well.
fn kind(word: &str) -> Option<(Phrase, &str)> {
    let kinds = KINDS.iter().filter(|(kind, _)| *kind > MediaKind::Raw);
    let mut names = kinds.flat_map(|(kind, names)| names.iter().map(move |name| (kind, *name)));
    names.find_map(|(kind, name)| {
        let rest = after(word, &name.to_lowercase())?;
        let plural = rest.strip_prefix('s').filter(|_| name.is_ascii());
        let term = Term {
            flags: kind.flag(),
            ..Term::default()
        };
        let phrase = Phrase::condition(term).or_searched(name).pictured();
        Some((phrase, plural.unwrap_or(rest)))
    })
}

fn edited(word: &str) -> Option<(Phrase, &str)> {
    ["編集済み", "編集済", "edited"].iter().find_map(|name| {
        let rest = after(word, name)?;
        let term = Term {
            flags: EDITED,
            ..Term::default()
        };
        Some((Phrase::condition(term).or_searched(name), rest))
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

fn yearly(word: &str) -> Option<(Phrase, &str)> {
    YEARLY.iter().find_map(|(name, days)| {
        let rest = after(word, name)?;
        let term = Term {
            yearly: days.to_vec(),
            ..Term::default()
        };
        Some((Phrase::condition(term).or_named(name).pictured(), rest))
    })
}

pub(super) fn is_filler(word: &str) -> bool {
    FILLERS.contains(&word)
}

fn filler(word: &str) -> Option<(Phrase, &str)> {
    FILLERS.iter().find_map(|name| {
        let rest = after(word, name)?;
        let mut phrase = Phrase::words(name);
        phrase.kind = Kind::Filler;
        Some((phrase, rest))
    })
}
