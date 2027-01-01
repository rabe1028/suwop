//! What a provider says about a photo beyond the evidence for moves and deletions.
//! These facts only serve browsing, search and the information panel.
use crate::model::AssetKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// `Photos`, `Videos`, `Live` and `Raw` follow from the resources of a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Photos,
    Videos,
    Live,
    Raw,
    Screenshots,
    Panoramas,
    Portraits,
    Hdr,
    Animated,
    Spatial,
    SlowMotion,
    TimeLapse,
    ScreenRecordings,
    Cinematic,
    Selfies,
    Bursts,
    LongExposure,
    Looping,
}

/// The bit of an edited photo among the flags of the catalog.
pub const EDITED: i64 = 1 << 22;
/// The bit of a photo with this many stars, from 1 to 5.
#[must_use]
pub const fn rated(stars: u8) -> i64 {
    1 << (24 + stars)
}

impl MediaKind {
    /// `Photos` has no bit of its own. The low byte holds what the resources tell.
    #[must_use]
    pub const fn flag(self) -> i64 {
        match self {
            Self::Photos => 0,
            Self::Videos => 2,
            Self::Live => 4,
            Self::Raw => 8,
            _ => 1 << (self as u8 + 4),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetPerson {
    pub id: String,
    pub name: String,
}

/// An absent field was not fetched. An empty string or list is a known empty value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetMetadata {
    #[serde(default)]
    pub kinds: Vec<MediaKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_edited: Option<bool>,
    /// Seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<f64>,
    /// Seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, rename = "burstID", skip_serializing_if = "Option::is_none")]
    pub burst_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub represents_burst: Option<bool>,
    /// 1 to 5, or 0 for a photo known to have no rating.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// Set while `caption` is only the beginning of a longer text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_truncated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people: Option<Vec<AssetPerson>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_make: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<String>,
    /// The f-number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aperture: Option<f64>,
    /// Seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iso: Option<u32>,
    /// Millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focal_length: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetMetadataEntry {
    pub key: AssetKey,
    pub metadata: AssetMetadata,
}

const CAPTION_BYTES: usize = 16 * 1024;
const PAGED_CAPTION_BYTES: usize = 2 * 1024;
const WORD_BYTES: usize = 256;
const MOST_WORDS: usize = 64;
const PAGED_WORD_BYTES: usize = 64;
const MOST_PAGED_WORDS: usize = 24;

struct Limits {
    caption: usize,
    word: usize,
    words: usize,
}

const KEPT: Limits = Limits {
    caption: CAPTION_BYTES,
    word: WORD_BYTES,
    words: MOST_WORDS,
};

pub(crate) fn distinct_words(words: &[String]) -> Vec<String> {
    distinct(words, &KEPT)
}

pub(crate) fn known_people(people: Vec<AssetPerson>) -> Vec<AssetPerson> {
    known(people, &KEPT)
}

impl AssetMetadata {
    /// A later reading. A field that it could not read keeps what is known.
    #[must_use]
    pub fn refreshed(self, fresh: Self) -> Self {
        let caption_truncated = if fresh.caption.is_some() {
            fresh.caption_truncated
        } else {
            self.caption_truncated
        };
        Self {
            kinds: fresh.kinds,
            is_edited: fresh.is_edited.or(self.is_edited),
            added_at: fresh.added_at.or(self.added_at),
            duration: fresh.duration.or(self.duration),
            width: fresh.width.or(self.width),
            height: fresh.height.or(self.height),
            burst_id: fresh.burst_id.or(self.burst_id),
            represents_burst: fresh.represents_burst.or(self.represents_burst),
            rating: fresh.rating.or(self.rating),
            caption: fresh.caption.or(self.caption),
            caption_truncated,
            keywords: fresh.keywords.or(self.keywords),
            people: fresh.people.or(self.people),
            city: fresh.city.or(self.city),
            state: fresh.state.or(self.state),
            country: fresh.country.or(self.country),
            camera_make: fresh.camera_make.or(self.camera_make),
            camera_model: fresh.camera_model.or(self.camera_model),
            lens: fresh.lens.or(self.lens),
            aperture: fresh.aperture.or(self.aperture),
            exposure_time: fresh.exposure_time.or(self.exposure_time),
            iso: fresh.iso.or(self.iso),
            focal_length: fresh.focal_length.or(self.focal_length),
        }
    }

    /// Drops impossible values and cuts texts to what the catalog keeps.
    #[must_use]
    pub fn normalized(self) -> Self {
        self.within(&KEPT)
    }

    /// The same for one record of a scan page, which has to share the reply with 255 others.
    #[must_use]
    pub fn paged(self) -> Self {
        self.within(&Limits {
            caption: PAGED_CAPTION_BYTES,
            word: PAGED_WORD_BYTES,
            words: MOST_PAGED_WORDS,
        })
    }

    fn within(mut self, limits: &Limits) -> Self {
        self.kinds.retain(|kind| *kind > MediaKind::Raw);
        self.kinds.sort_unstable();
        self.kinds.dedup();
        self.rating = self.rating.filter(|rating| *rating <= 5);
        self.added_at = self.added_at.filter(|at| at.is_finite());
        for size in [&mut self.width, &mut self.height, &mut self.iso] {
            *size = size.filter(|size| *size > 0);
        }
        for amount in [
            &mut self.duration,
            &mut self.aperture,
            &mut self.exposure_time,
            &mut self.focal_length,
        ] {
            *amount = amount.filter(|amount| amount.is_finite() && *amount > 0.);
        }
        for word in [
            &mut self.burst_id,
            &mut self.city,
            &mut self.state,
            &mut self.country,
            &mut self.camera_make,
            &mut self.camera_model,
            &mut self.lens,
        ] {
            *word = word.take().and_then(|word| named(&word, limits.word));
        }
        if let Some(caption) = self.caption.take() {
            let kept = cut(&caption, limits.caption);
            if kept.len() < caption.len() {
                self.caption_truncated = Some(true);
            }
            self.caption = Some(kept.into());
        } else {
            self.caption_truncated = None;
        }
        self.keywords = self.keywords.take().map(|words| distinct(&words, limits));
        self.people = self.people.take().map(|people| known(people, limits));
        self
    }
}

/// A person without a name keeps an empty one, and is the first to go when there are too many.
fn known(people: Vec<AssetPerson>, limits: &Limits) -> Vec<AssetPerson> {
    let mut seen = BTreeSet::new();
    let (named, unnamed): (Vec<_>, Vec<_>) = people
        .into_iter()
        .filter(|person| !person.id.is_empty() && person.id.len() <= WORD_BYTES)
        .map(|person| AssetPerson {
            name: named(&person.name, limits.word).unwrap_or_default(),
            id: person.id,
        })
        .partition(|person| !person.name.is_empty());
    named
        .into_iter()
        .chain(unnamed)
        .filter(|person| seen.insert(person.id.clone()))
        .take(limits.words)
        .collect()
}

fn distinct(words: &[String], limits: &Limits) -> Vec<String> {
    let mut seen = BTreeSet::new();
    words
        .iter()
        .filter_map(|word| named(word, limits.word))
        .filter(|word| seen.insert(word.clone()))
        .take(limits.words)
        .collect()
}

/// A single line without surrounding blanks.
pub(crate) fn named(text: &str, bytes: usize) -> Option<String> {
    let line = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let kept = cut(&line, bytes).trim_end();
    (!kept.is_empty()).then(|| kept.into())
}

pub(crate) fn cut(text: &str, bytes: usize) -> &str {
    &text[..text.floor_char_boundary(bytes)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cut_between_characters_and_say_so() {
        let long = AssetMetadata {
            caption: Some("写".repeat(PAGED_CAPTION_BYTES)),
            ..Default::default()
        };
        let paged = long.paged();
        let caption = paged.caption.unwrap_or_default();
        assert!(caption.len() <= PAGED_CAPTION_BYTES && caption.len() > PAGED_CAPTION_BYTES - 3);
        assert!(caption.chars().all(|c| c == '写'));
        assert_eq!(paged.caption_truncated, Some(true));
        let short = AssetMetadata {
            caption: Some(String::new()),
            ..Default::default()
        }
        .paged();
        assert_eq!(short.caption.as_deref(), Some(""));
        assert_eq!(short.caption_truncated, None);
    }

    #[test]
    fn people_without_a_name_stay_but_never_push_out_a_named_one() {
        let person = |id: usize, name: &str| AssetPerson {
            id: id.to_string(),
            name: name.into(),
        };
        let kept = |people: Vec<AssetPerson>| {
            let said = AssetMetadata {
                people: Some(people),
                ..Default::default()
            };
            let people = said.paged().people.unwrap_or_default();
            people.into_iter().map(|person| (person.id, person.name))
        };
        let few = vec![
            person(1, " \n"),
            person(2, ""),
            person(2, " 花子 "),
            person(3, "太郎"),
            person(3, ""),
        ];
        let expected = [("2", "花子"), ("3", "太郎"), ("1", "")];
        assert!(kept(few).eq(expected.map(|(id, name)| (id.into(), name.into()))));
        let crowd = (0..MOST_PAGED_WORDS)
            .map(|id| person(id, ""))
            .chain([person(100, "花子")])
            .collect();
        let kept = kept(crowd).collect::<Vec<_>>();
        assert_eq!(kept.len(), MOST_PAGED_WORDS);
        assert_eq!(kept[0], ("100".into(), "花子".into()));
        let without_id = AssetPerson {
            id: String::new(),
            name: "花子".into(),
        };
        assert_eq!(known_people(vec![without_id]).len(), 0);
    }

    #[test]
    fn unknown_values_stay_apart_from_empty_ones() {
        assert_eq!(AssetMetadata::default().normalized().keywords, None);
        let empty = AssetMetadata {
            keywords: Some(vec![" ".into(), "海".into(), "海".into()]),
            rating: Some(9),
            duration: Some(-1.),
            width: Some(0),
            kinds: vec![MediaKind::Hdr, MediaKind::Raw, MediaKind::Hdr],
            ..Default::default()
        }
        .normalized();
        assert_eq!(empty.keywords, Some(vec!["海".into()]));
        assert_eq!(empty.kinds, [MediaKind::Hdr]);
        assert_eq!(
            (empty.rating, empty.duration, empty.width),
            (None, None, None)
        );
    }

    #[test]
    fn a_reading_replaces_what_it_read_and_keeps_the_rest() {
        let known = AssetMetadata {
            kinds: vec![MediaKind::Bursts],
            caption: Some("長い説明の先頭".into()),
            caption_truncated: Some(true),
            keywords: Some(vec!["海".into()]),
            rating: Some(4),
            city: Some("京都市".into()),
            ..Default::default()
        };
        let unread = known.clone().refreshed(AssetMetadata {
            kinds: known.kinds.clone(),
            ..Default::default()
        });
        assert_eq!(unread, known);
        let read = known.refreshed(AssetMetadata {
            caption: Some(String::new()),
            keywords: Some(vec![]),
            rating: Some(0),
            ..Default::default()
        });
        assert_eq!(read.caption.as_deref(), Some(""));
        assert_eq!(read.caption_truncated, None);
        assert_eq!(read.keywords, Some(vec![]));
        assert_eq!(read.rating, Some(0));
        assert_eq!(read.city.as_deref(), Some("京都市"));
        assert_eq!(read.kinds, [] as [MediaKind; 0]);
    }
}
