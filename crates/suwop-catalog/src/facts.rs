//! Turns what is known about a photo into the columns that browsing and search read.
use crate::{
    ReadTx, Result, WriteTx, assets,
    browse::Member,
    facets::{Facet, FacetKind},
    folding::same_kana,
    insight::{InsightOutcome, PlaceName, SceneLabel},
    metadata::{AssetMetadata, AssetMetadataEntry, AssetPerson, EDITED, rated},
    model::AssetKey,
};
use rusqlite::{Connection, OptionalExtension, params};

/// Each line of a searched text starts with the field it came from. File names have no mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextField {
    Name,
    Description,
    Keyword,
    Person,
    Place,
    Recognized,
    Scene,
    Camera,
}

/// Words come from people and servers, so none may pass for a mark or a line break.
pub(crate) fn searched_line<'a>(
    field: TextField,
    words: impl IntoIterator<Item = &'a str>,
) -> String {
    let words = words
        .into_iter()
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    if words.is_empty() {
        return String::new();
    }
    let plain = words.join(" ").replace(char::is_control, " ");
    let mut line = String::with_capacity(plain.len() + 2);
    if field != TextField::Name {
        line.push(char::from(field as u8));
    }
    line.push_str(&same_kana(&plain));
    line.push('\n');
    line
}

#[derive(Debug, Default)]
pub(crate) struct Facts {
    scope: i64,
    metadata: AssetMetadata,
    metadata_read: bool,
    app_description: Option<String>,
    recognized: Option<String>,
    place: Option<PlaceName>,
    labels: Option<Vec<SceneLabel>>,
    scene: Vec<String>,
    found: Option<Vec<AssetPerson>>,
}

/// What is known about one copy of a photo. An absent value was not read or analyzed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopyFacts {
    pub metadata: Option<AssetMetadata>,
    pub app_description: Option<String>,
    /// What the app found, or else what the library names.
    pub place: Option<PlaceName>,
    pub labels: Option<Vec<SceneLabel>>,
    /// Those that the library names, or else those that the app found.
    pub people: Option<Vec<AssetPerson>>,
    pub has_recognized_text: Option<bool>,
}

impl From<Facts> for CopyFacts {
    fn from(facts: Facts) -> Self {
        let named = PlaceName {
            country: facts.metadata.country.clone(),
            state: facts.metadata.state.clone(),
            city: facts.metadata.city.clone(),
            ..PlaceName::default()
        };
        let known = |place: &PlaceName| *place != PlaceName::default();
        Self {
            place: facts
                .place
                .clone()
                .filter(known)
                .or_else(|| Some(named).filter(known))
                .or(facts.place),
            people: facts.metadata.people.clone().or(facts.found),
            metadata: facts.metadata_read.then_some(facts.metadata),
            app_description: facts.app_description,
            labels: facts.labels,
            has_recognized_text: facts.recognized.map(|text| !text.trim().is_empty()),
        }
    }
}

impl ReadTx<'_> {
    /// Takes a member that `photo_members` returned, so that Apple photos stay unread before
    /// the grant. Absent for a copy that the ordinary library does not show.
    pub fn copy_facts(&self, member: &Member) -> Result<Option<CopyFacts>> {
        let Some(pk) = assets::lookup(self.db, &member.asset.key)? else {
            return Ok(None);
        };
        Ok(Facts::of_ordinary(self.db, pk)?.map(Into::into))
    }
}

impl Facts {
    /// Nothing for a photo that is hidden, protected, held or only shown on request.
    pub(crate) fn load(db: &Connection, pk: i64) -> Result<Self> {
        Ok(Self::of_ordinary(db, pk)?.unwrap_or_default())
    }

    fn of_ordinary(db: &Connection, pk: i64) -> Result<Option<Self>> {
        let Some((scope, metadata, app_description, analysis)) = db
            .prepare_cached(
                "SELECT a.scope_id, (SELECT body FROM asset_metadata WHERE asset_pk=a.pk),
                     (SELECT body FROM app_description WHERE asset=a.analysis_id), a.analysis_id
                 FROM asset a WHERE a.pk=? AND a.eligible
                 AND a.hard_blocks+a.soft_blocks+a.duplicate_in_scan=0
                 AND a.immich_visibility IS NOT 2",
            )?
            .query_row([pk], |row| {
                Ok((
                    row.get(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get(2)?,
                    row.get::<_, Option<i64>>(3)?,
                ))
            })
            .optional()?
        else {
            return Ok(None);
        };
        let mut facts = Self {
            scope,
            metadata_read: metadata.is_some(),
            metadata: metadata
                .map(|body| serde_json::from_str(&body))
                .transpose()?
                .unwrap_or_default(),
            app_description,
            ..Self::default()
        };
        if analysis.is_some() {
            facts.add_insights(db, pk)?;
        }
        Ok(Some(facts))
    }

    fn add_insights(&mut self, db: &Connection, pk: i64) -> Result<()> {
        let mut query = db.prepare_cached(
            "SELECT i.body FROM asset a JOIN insight i ON i.asset=a.analysis_id
                 AND i.revision=a.analysis_revision WHERE a.pk=? AND i.failed=0",
        )?;
        for body in query.query_map([pk], |row| row.get::<_, String>(0))? {
            match serde_json::from_str(&body?)? {
                InsightOutcome::Text { text } => self.recognized = Some(text),
                InsightOutcome::Place { place } => self.place = Some(place),
                InsightOutcome::Scene { labels, words } => {
                    self.labels = Some(labels);
                    self.scene = words;
                }
                InsightOutcome::People { people } => self.found = Some(people),
                InsightOutcome::Failed { .. } => {}
            }
        }
        Ok(())
    }

    pub(crate) fn flags(&self) -> i64 {
        let kinds = self.metadata.kinds.iter().fold(0, |all, k| all | k.flag());
        let edited = i64::from(self.metadata.is_edited == Some(true)) * EDITED;
        let stars = self.metadata.rating.filter(|stars| *stars > 0);
        kinds | edited | stars.map_or(0, rated)
    }

    pub(crate) fn added(&self) -> Option<f64> {
        self.metadata.added_at
    }

    /// The people that the library names, or else those that the app found itself.
    fn people(&self) -> &[AssetPerson] {
        let people = self.metadata.people.as_ref().or(self.found.as_ref());
        people.map_or(&[], Vec::as_slice)
    }

    fn keywords(&self) -> &[String] {
        self.metadata.keywords.as_deref().unwrap_or_default()
    }

    fn places(&self) -> Vec<&str> {
        let said = &self.metadata;
        let found = self.place.iter().flat_map(|place| {
            [
                &place.country,
                &place.state,
                &place.city,
                &place.district,
                &place.name,
            ]
        });
        let mut names = vec![];
        for name in [&said.country, &said.state, &said.city]
            .into_iter()
            .chain(found)
            .flatten()
        {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        names
    }

    /// What people wrote or confirmed about the photo.
    pub(crate) fn text(&self) -> String {
        let captions = [&self.app_description, &self.metadata.caption];
        [
            searched_line(
                TextField::Description,
                captions.into_iter().flatten().map(String::as_str),
            ),
            searched_line(
                TextField::Keyword,
                self.keywords().iter().map(String::as_str),
            ),
            searched_line(
                TextField::Person,
                self.people().iter().map(|person| person.name.as_str()),
            ),
            searched_line(TextField::Place, self.places()),
        ]
        .concat()
    }

    /// Kept apart from `text`, so that a search for a date does not find a printed one.
    pub(crate) fn contents(&self) -> String {
        let labels = self.labels.iter().flatten();
        let labels = labels.flat_map(|label| label.names().iter().copied());
        let scene = self.scene.iter().map(String::as_str);
        let camera = [
            &self.metadata.camera_make,
            &self.metadata.camera_model,
            &self.metadata.lens,
        ];
        [
            searched_line(TextField::Recognized, self.recognized.as_deref()),
            searched_line(TextField::Scene, labels.chain(scene)),
            searched_line(
                TextField::Camera,
                camera.into_iter().flatten().map(String::as_str),
            ),
        ]
        .concat()
    }

    pub(crate) fn facets(&self) -> Vec<Facet> {
        let keywords = self.keywords().iter();
        let people = self.people().iter();
        let mut facets = keywords
            .map(|word| Facet::shared(FacetKind::Keyword, word))
            .chain(
                self.places()
                    .into_iter()
                    .map(|name| Facet::shared(FacetKind::Place, name)),
            )
            .chain(people.map(|person| Facet::person(self.scope, person)))
            .chain(self.labels.iter().flatten().map(|l| Facet::label(*l)))
            .collect::<Vec<_>>();
        facets.sort_unstable();
        facets.dedup_by(|next, kept| next.identity() == kept.identity());
        facets
    }
}

impl WriteTx<'_> {
    /// Replaces everything a provider said about photos that the catalog already holds, so an
    /// absent field erases a known one. Searched texts and filters follow in the same commit.
    /// Unlike a changed photo, changed facts never disturb an operation on that photo.
    pub fn put_metadata(&mut self, entries: &[AssetMetadataEntry]) -> Result<()> {
        for entry in entries {
            let known: Option<(i64, bool, Option<String>)> = self
                .db
                .prepare_cached(
                    "SELECT a.pk, (s.provider<>0 OR a.apple_visibility=1)
                         AND a.immich_visibility IS NOT 2,
                         (SELECT body FROM asset_metadata WHERE asset_pk=a.pk)
                     FROM scope s JOIN asset a ON a.scope_id=s.id
                     WHERE s.provider=? AND s.name=? AND a.native_id=?",
                )?
                .query_row(
                    params![
                        entry.key.provider as i64,
                        entry.key.scope,
                        entry.key.asset_id
                    ],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let Some((pk, visible, stored)) = known else {
                continue;
            };
            let body = visible
                .then(|| serde_json::to_string(&entry.metadata.clone().normalized()))
                .transpose()?;
            if body == stored {
                continue;
            }
            if let Some(body) = body {
                self.db
                    .prepare_cached("INSERT OR REPLACE INTO asset_metadata VALUES(?,?)")?
                    .execute(params![pk, body])?;
            } else {
                self.forget_facts(pk)?;
            }
            self.dirty.learned(pk);
        }
        Ok(())
    }

    /// Keywords and people that could not be read this time stay as they were last read.
    pub fn keep_known_words(&self, entries: &mut [AssetMetadataEntry]) -> Result<()> {
        for AssetMetadataEntry { key, metadata } in entries {
            if metadata.keywords.is_none() || metadata.people.is_none() {
                let known = self.known_metadata(key)?;
                metadata.keywords = metadata.keywords.take().or(known.keywords);
                metadata.people = metadata.people.take().or(known.people);
            }
        }
        Ok(())
    }

    fn known_metadata(&self, key: &AssetKey) -> Result<AssetMetadata> {
        let stored: Option<String> = self
            .db
            .prepare_cached(
                "SELECT m.body FROM scope s JOIN asset a ON a.scope_id=s.id
                 JOIN asset_metadata m ON m.asset_pk=a.pk
                 WHERE s.provider=? AND s.name=? AND a.native_id=?",
            )?
            .query_row(
                params![key.provider as i64, key.scope, key.asset_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(stored
            .map(|body| serde_json::from_str(&body))
            .transpose()?
            .unwrap_or_default())
    }

    /// The caption alone, once a library confirmed an edit of it.
    pub fn set_caption(&mut self, key: &AssetKey, caption: &str) -> Result<()> {
        let known = self.known_metadata(key)?;
        self.put_metadata(&[AssetMetadataEntry {
            key: key.clone(),
            metadata: AssetMetadata {
                caption: Some(caption.into()),
                caption_truncated: None,
                ..known
            },
        }])
    }

    pub(crate) fn forget_facts(&self, pk: i64) -> Result<()> {
        self.db
            .prepare_cached(
                "DELETE FROM insight WHERE asset=(SELECT analysis_id FROM asset WHERE pk=?)",
            )?
            .execute([pk])?;
        self.db
            .prepare_cached("DELETE FROM asset_metadata WHERE asset_pk=?")?
            .execute([pk])?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/facts.rs"]
mod tests;
