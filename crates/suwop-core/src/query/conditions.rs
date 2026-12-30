use super::{
    AlbumKey, Grouping, Provider, ReadTx, Result, SessionSnapshot, StoreError, WindowSource,
    gallery,
};
use crate::{albums::StoredCollection, browser::BrowserOptions};
use std::collections::BTreeMap;
use suwop_repository::{
    choice::Choice,
    facets::FacetKind,
    folding::same_kana,
    insight::SceneLabel,
    metadata::{EDITED, MediaKind, rated},
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PersonKey {
    pub scope: String,
    pub id: String,
}

/// The photos of an album keep the order of the album unless one of these is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum AlbumPhotoOrder {
    Original,
    Newest,
    Oldest,
}

/// A photo has to carry every keyword and every person, on any of its visible copies.
/// The values of the other lists are alternatives. Different fields all apply.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoConditions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<bool>,
    #[serde(default)]
    pub kinds: Vec<MediaKind>,
    /// 0 stands for photos without a rating.
    #[serde(default)]
    pub ratings: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_rating: Option<u8>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub people: Vec<PersonKey>,
    #[serde(default)]
    pub labels: Vec<SceneLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub without_album: Option<bool>,
    /// Has no effect while `kinds` asks for screenshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_screenshots: Option<bool>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MediaKindTally {
    pub spec: BrowserOptions,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MediaKindReply {
    pub seq: u64,
    pub kinds: Vec<MediaKindCount>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MediaKindCount {
    pub kind: MediaKind,
    pub count: u32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CollectionLookup {
    pub keys: Vec<AlbumKey>,
}

impl MediaKindTally {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<MediaKindReply> {
        Ok(MediaKindReply {
            seq,
            kinds: self.counts(tx, session)?,
        })
    }

    pub(super) fn counts(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
    ) -> Result<Vec<MediaKindCount>> {
        let mut spec = self.spec.clone();
        let mut tidy = false;
        if let Some(conditions) = &mut spec.conditions {
            tidy = conditions.hides_screenshots();
            conditions.kinds.clear();
            conditions.hide_screenshots = None;
        }
        let tally = gallery::browse(tx, session, &spec, Grouping::All)?.flag_tally()?;
        Ok(counted(&tally, tidy))
    }
}
impl CollectionLookup {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<StoredCollection>> {
        if self.keys.len() > 100 {
            return Err(StoreError::Invalid);
        }
        let mut libraries: BTreeMap<(Provider, &str), Vec<&str>> = BTreeMap::new();
        for key in &self.keys {
            if key.provider != Provider::Apple || session.apple_ok {
                libraries
                    .entry((key.provider, &key.scope))
                    .or_default()
                    .push(&key.album_id);
            }
        }
        let mut found = BTreeMap::new();
        for ((provider, scope), ids) in libraries {
            for collection in tx.collections::<StoredCollection>(provider, scope, &ids)? {
                found.insert(collection.key.clone(), collection);
            }
        }
        Ok(self
            .keys
            .iter()
            .filter_map(|key| found.remove(key))
            .collect())
    }
}

pub(super) const KINDS: [MediaKind; 18] = [
    MediaKind::Photos,
    MediaKind::Videos,
    MediaKind::Live,
    MediaKind::Raw,
    MediaKind::Screenshots,
    MediaKind::Panoramas,
    MediaKind::Portraits,
    MediaKind::Hdr,
    MediaKind::Animated,
    MediaKind::Spatial,
    MediaKind::SlowMotion,
    MediaKind::TimeLapse,
    MediaKind::ScreenRecordings,
    MediaKind::Cinematic,
    MediaKind::Selfies,
    MediaKind::Bursts,
    MediaKind::LongExposure,
    MediaKind::Looping,
];
const FAVORITE: i64 = 1;
const MOST_VALUES: usize = 64;

/// Kinds without a photo are left out, so that nobody offers an empty one.
/// Choosing screenshots shows them even while they are hidden, so their own count stays.
pub(super) fn counted(tally: &[(i64, u32)], without_screenshots: bool) -> Vec<MediaKindCount> {
    let screenshot = MediaKind::Screenshots.flag();
    KINDS
        .into_iter()
        .map(|kind| MediaKindCount {
            kind,
            count: tally
                .iter()
                .filter(|(flags, _)| match kind {
                    MediaKind::Photos => flags & MediaKind::Videos.flag() == 0,
                    _ => flags & kind.flag() != 0,
                })
                .filter(|(flags, _)| {
                    !without_screenshots
                        || kind == MediaKind::Screenshots
                        || flags & screenshot == 0
                })
                .map(|(_, count)| count)
                .sum(),
        })
        .filter(|kind| kind.count > 0)
        .collect()
}

pub(super) fn of_kinds(kinds: &[MediaKind]) -> Choice {
    Choice::Flags {
        any: kinds.iter().fold(0, |any, kind| any | kind.flag()),
        lacking: kinds
            .iter()
            .filter(|kind| **kind == MediaKind::Photos)
            .map(|_| MediaKind::Videos.flag())
            .collect(),
    }
}

/// 0 stands for photos without a star.
pub(super) fn with_stars(stars: impl IntoIterator<Item = u8>) -> Choice {
    let (mut any, mut lacking) = (0, vec![]);
    for stars in stars {
        if stars == 0 {
            lacking.push((1..=5).fold(0, |all, stars| all | rated(stars)));
        } else {
            any |= rated(stars);
        }
    }
    Choice::Flags { any, lacking }
}

fn flagged(bit: i64, wanted: bool) -> Choice {
    if wanted {
        Choice::Flags {
            any: bit,
            lacking: vec![],
        }
    } else {
        Choice::Flags {
            any: 0,
            lacking: vec![bit],
        }
    }
}

impl PhotoConditions {
    fn check(&self) -> Result<()> {
        let lists = [self.keywords.len(), self.people.len(), self.ratings.len()];
        let stars = self.ratings.iter().chain(&self.minimum_rating);
        if lists.into_iter().any(|length| length > MOST_VALUES) || stars.max() > Some(&5) {
            return Err(StoreError::Invalid);
        }
        Ok(())
    }

    fn flags(&self) -> Vec<Choice> {
        let mut choices = vec![];
        choices.extend(self.favorite.map(|wanted| flagged(FAVORITE, wanted)));
        choices.extend(self.edited.map(|wanted| flagged(EDITED, wanted)));
        if !self.kinds.is_empty() {
            choices.push(of_kinds(&self.kinds));
        }
        if !self.ratings.is_empty() {
            choices.push(with_stars(self.ratings.iter().copied()));
        }
        if let Some(least @ 1..) = self.minimum_rating {
            choices.push(with_stars(least..=5));
        }
        if self.hides_screenshots() {
            choices.push(flagged(MediaKind::Screenshots.flag(), false));
        }
        choices
    }

    /// Counting kinds then has to look beyond the photos that meet these conditions.
    pub(super) fn chooses_kinds(&self) -> bool {
        !self.kinds.is_empty() || self.hides_screenshots()
    }

    fn hides_screenshots(&self) -> bool {
        self.hide_screenshots == Some(true) && !self.kinds.contains(&MediaKind::Screenshots)
    }

    /// A value that no photo has becomes a condition that no photo meets.
    pub(super) fn choices(&self, tx: &ReadTx<'_>) -> Result<Vec<Choice>> {
        self.check()?;
        let mut choices = self.flags();
        for word in &self.keywords {
            let id = tx.facet(FacetKind::Keyword, None, &same_kana(word.trim()))?;
            choices.push(Choice::Facet(id.into_iter().collect()));
        }
        for person in &self.people {
            let id = tx.facet(FacetKind::Person, Some(&person.scope), &person.id)?;
            choices.push(Choice::Facet(id.into_iter().collect()));
        }
        if !self.labels.is_empty() {
            let mut ids = vec![];
            for label in &self.labels {
                ids.extend(tx.facet(FacetKind::Label, None, &(*label as u8).to_string())?);
            }
            choices.push(Choice::Facet(ids));
        }
        if self.without_album == Some(true) {
            choices.push(Choice::WithoutAlbum);
        }
        Ok(choices)
    }

    /// The flags that decide which photos meet these conditions.
    pub(super) fn watched_flags(&self) -> i64 {
        self.flags().iter().fold(0, |all, choice| match choice {
            Choice::Flags { any, lacking } => lacking.iter().fold(all | any, |all, b| all | b),
            _ => all,
        })
    }

    pub(super) fn needs_facets(&self) -> bool {
        !(self.keywords.is_empty() && self.people.is_empty() && self.labels.is_empty())
    }
}

/// Newest first or not. Absent for the order of the album and for every other window.
pub(super) fn album_newest_first(spec: &BrowserOptions) -> Option<bool> {
    if !matches!(spec.source, Some(WindowSource::Album(_))) {
        return None;
    }
    match spec.album_order? {
        AlbumPhotoOrder::Original => None,
        AlbumPhotoOrder::Newest => Some(true),
        AlbumPhotoOrder::Oldest => Some(false),
    }
}
