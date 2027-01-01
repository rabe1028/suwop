use super::{
    super::{PersonKey, PreviewRef, ReadTx, Result, SessionSnapshot, bounded, masks},
    covers,
};
use suwop_repository::{facets::FacetKind, organization::PersonPlace};

const KEY_LIMIT: u32 = 50;

/// People with a name are first, then those on the most photos. Hidden people are not in the catalog.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct People {
    pub after: Option<PersonCursor>,
    /// Empty means everyone.
    #[serde(default)]
    pub keys: Vec<PersonKey>,
    pub limit: u32,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PersonCursor {
    pub is_unnamed: bool,
    pub count: u32,
    pub id: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PersonSummary {
    pub key: PersonKey,
    pub name: String,
    pub count: u32,
    pub cover: Option<PreviewRef>,
    pub cursor: PersonCursor,
}

impl People {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<PersonSummary>> {
        bounded(self.limit, 100)?;
        let chosen = if self.keys.is_empty() {
            None
        } else {
            bounded(
                u32::try_from(self.keys.len()).unwrap_or(u32::MAX),
                KEY_LIMIT,
            )?;
            let mut facets = vec![];
            for key in &self.keys {
                facets.extend(tx.facet(FacetKind::Person, Some(&key.scope), &key.id)?);
            }
            Some(facets)
        };
        let after = self.after.map(|cursor| PersonPlace {
            is_unnamed: cursor.is_unnamed,
            photos: cursor.count,
            facet: cursor.id,
        });
        let people = tx.people(
            masks(tx, s)?.0,
            s.apple_ok,
            chosen.as_deref(),
            after,
            self.limit,
        )?;
        let covers = covers(tx, s, people.iter().filter_map(|person| person.shown.cover))?;
        Ok(people
            .into_iter()
            .map(|person| PersonSummary {
                cursor: PersonCursor {
                    is_unnamed: person.name.is_empty(),
                    count: person.shown.photos,
                    id: person.facet,
                },
                key: PersonKey {
                    scope: person.scope,
                    id: person.native,
                },
                name: person.name,
                count: person.shown.photos,
                cover: person
                    .shown
                    .cover
                    .and_then(|photo| covers.get(&photo).cloned()),
            })
            .collect())
    }
}
