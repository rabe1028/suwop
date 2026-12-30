use super::{
    AlbumKey, BrowserOptions, Grouping, MediaKindTally, PersonKey, PhotoConditions, ReadTx, Result,
    SessionSnapshot, StoreError, WindowSource, albums, bounded, gallery, search::phrases,
};
use crate::search::{self, Phrase, can_be_narrowed, names::KINDS, same_kana};
use std::cmp::Reverse;
use suwop_repository::{
    browse::{Browse, CommonFacet},
    facets::FacetKind,
    insight::SceneLabel,
    metadata::MediaKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SuggestionAxis {
    Person,
    Place,
    Keyword,
    Album,
    Kind,
    Label,
    Year,
}

/// `word` is the unfinished last word. An empty word asks for the most frequent values.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SuggestionSearch {
    pub word: String,
    /// The finished part of the search. Counts only include photos that meet it.
    pub spec: BrowserOptions,
    /// Empty means every axis.
    #[serde(default)]
    pub axes: Vec<SuggestionAxis>,
    /// The most suggestions of each axis.
    pub limit: u32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SuggestionReply {
    pub seq: u64,
    pub suggestions: Vec<SearchSuggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchSuggestion {
    pub axis: SuggestionAxis,
    pub text: String,
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<PersonKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<AlbumKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<MediaKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<SceneLabel>,
}

const AXES: [SuggestionAxis; 7] = [
    SuggestionAxis::Person,
    SuggestionAxis::Place,
    SuggestionAxis::Keyword,
    SuggestionAxis::Album,
    SuggestionAxis::Kind,
    SuggestionAxis::Label,
    SuggestionAxis::Year,
];

impl SuggestionSearch {
    /// Each count is what the search shows once that value is added to it.
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<SuggestionReply> {
        bounded(self.limit, 20)?;
        if self.axes.len() > AXES.len() {
            return Err(StoreError::Invalid);
        }
        let axes = if self.axes.is_empty() {
            &AXES[..]
        } else {
            &self.axes
        };
        let values = Values {
            tx,
            session,
            spec: &self.spec,
            window: gallery::browse(tx, session, &self.spec, Grouping::All)?.settled()?,
            word: same_kana(self.word.trim()),
            limit: self.limit,
        };
        let mut suggestions = vec![];
        for axis in axes {
            suggestions.append(&mut values.of(*axis)?);
        }
        Ok(SuggestionReply { seq, suggestions })
    }
}

struct Values<'a> {
    tx: &'a ReadTx<'a>,
    session: &'a SessionSnapshot,
    spec: &'a BrowserOptions,
    window: Browse<'a>,
    word: String,
    limit: u32,
}

fn suggestion(axis: SuggestionAxis, text: String, count: u32) -> SearchSuggestion {
    SearchSuggestion {
        axis,
        text,
        count,
        person: None,
        album: None,
        kind: None,
        label: None,
    }
}

impl<'a> Values<'a> {
    fn of(&self, axis: SuggestionAxis) -> Result<Vec<SearchSuggestion>> {
        match axis {
            SuggestionAxis::Person => self.people(),
            SuggestionAxis::Place => self.places(),
            SuggestionAxis::Keyword => self.keywords(),
            SuggestionAxis::Album => self.albums(),
            SuggestionAxis::Kind => self.kinds(),
            SuggestionAxis::Label => self.labels(),
            SuggestionAxis::Year => self.years(),
        }
    }

    fn browse(&self, spec: &BrowserOptions) -> Result<Browse<'a>> {
        gallery::browse(self.tx, self.session, spec, Grouping::All)
    }

    fn conditions(&self) -> PhotoConditions {
        self.spec.conditions.clone().unwrap_or_default()
    }

    fn common(&self, kind: FacetKind, chosen: &[i64]) -> Result<Vec<CommonFacet>> {
        self.window
            .common_facets(kind, &self.word, chosen, self.limit)
    }

    fn people(&self) -> Result<Vec<SearchSuggestion>> {
        let mut chosen = vec![];
        for person in self.conditions().people {
            let scope = Some(person.scope.as_str());
            chosen.extend(self.tx.facet(FacetKind::Person, scope, &person.id)?);
        }
        let found = self.common(FacetKind::Person, &chosen)?;
        let people = found.into_iter().filter_map(|person| {
            let key = PersonKey {
                scope: person.scope?,
                id: person.native,
            };
            Some(SearchSuggestion {
                person: Some(key),
                ..suggestion(SuggestionAxis::Person, person.name, person.photos)
            })
        });
        Ok(people.collect())
    }

    fn keywords(&self) -> Result<Vec<SearchSuggestion>> {
        let mut chosen = vec![];
        for word in self.conditions().keywords {
            let word = same_kana(word.trim());
            chosen.extend(self.tx.facet(FacetKind::Keyword, None, &word)?);
        }
        let found = self.common(FacetKind::Keyword, &chosen)?;
        let keywords = found
            .into_iter()
            .map(|word| suggestion(SuggestionAxis::Keyword, word.name, word.photos));
        Ok(keywords.collect())
    }

    /// A place joins the words of the search, which also look for it in names and captions.
    fn places(&self) -> Result<Vec<SearchSuggestion>> {
        let mut names = self
            .window
            .common_names(FacetKind::Place, &self.word, self.limit)?;
        let today = self.spec.reference_day.and_then(search::day);
        names.retain(|name| search::finds_the_name(name, today));
        self.added_words(SuggestionAxis::Place, names)
    }

    fn years(&self) -> Result<Vec<SearchSuggestion>> {
        let mut years = self.window.years()?;
        years.sort_by_key(|(year, photos)| Reverse((*photos, *year)));
        let names = years
            .into_iter()
            .map(|(year, _)| format!("{year}年"))
            .filter(|name| name.starts_with(&self.word))
            .take(self.limit as usize)
            .collect();
        self.added_words(SuggestionAxis::Year, names)
    }

    fn added_words(
        &self,
        axis: SuggestionAxis,
        names: Vec<String>,
    ) -> Result<Vec<SearchSuggestion>> {
        let typed = same_kana(&self.spec.query);
        let typed = typed.split_whitespace().collect::<Vec<_>>();
        let base = phrases(self.tx, self.session, self.spec)?;
        let (mut found, mut added) = (vec![], vec![]);
        for name in names {
            let folded = same_kana(&name);
            if folded.split_whitespace().all(|word| typed.contains(&word)) {
                continue;
            }
            let mut spec = self.spec.clone();
            spec.query = format!("{} {name}", spec.query);
            let all = match phrases(self.tx, self.session, &spec) {
                Err(StoreError::Invalid) => continue,
                all => all?,
            };
            let rest = all
                .strip_prefix(&base[..])
                .filter(|_| can_be_narrowed(&base));
            if rest.is_some_and(<[_]>::is_empty) {
                continue;
            }
            found.push((name, spec, rest.is_some()));
            added.extend(rest.map(|rest| {
                let rest = rest.iter().cloned().map(Phrase::into_term);
                rest.collect::<Vec<_>>()
            }));
        }
        let mut counts = self.window.photos_with(&added)?.map(Vec::into_iter);
        let mut suggestions = vec![];
        for (name, spec, only_adds) in found {
            let count = match &mut counts {
                Some(counts) if only_adds => counts.next().unwrap_or_default(),
                _ => self.browse(&spec)?.photos()?,
            };
            if count > 0 {
                suggestions.push(suggestion(axis, name, count));
            }
        }
        Ok(suggestions)
    }

    /// A search looks into one album at a time.
    fn albums(&self) -> Result<Vec<SearchSuggestion>> {
        if !matches!(self.spec.source, None | Some(WindowSource::Gallery)) {
            return Ok(vec![]);
        }
        let readable = albums::access(self.tx, self.session)?.readable;
        let found = self
            .window
            .common_albums(readable, &self.word, self.limit)?;
        let albums = found.into_iter().map(|album| SearchSuggestion {
            album: Some(AlbumKey {
                provider: album.provider,
                scope: album.scope,
                album_id: album.native,
            }),
            ..suggestion(SuggestionAxis::Album, album.title, album.photos)
        });
        Ok(albums.collect())
    }

    fn is_called(&self, names: &[&str]) -> bool {
        let mut names = names.iter().map(|name| same_kana(name));
        names.any(|name| name.starts_with(&self.word))
    }

    fn kinds(&self) -> Result<Vec<SearchSuggestion>> {
        let chosen = self.conditions().kinds;
        let tally = MediaKindTally {
            spec: self.spec.clone(),
        };
        let mut counts = tally.counts(self.tx, self.session)?;
        counts.sort_by_key(|kind| Reverse(kind.count));
        let named = counts.into_iter().filter_map(|count| {
            let (kind, names) = KINDS.iter().find(|(kind, _)| *kind == count.kind)?;
            (!chosen.contains(kind) && self.is_called(names)).then(|| SearchSuggestion {
                kind: Some(*kind),
                ..suggestion(SuggestionAxis::Kind, names[0].into(), count.count)
            })
        });
        Ok(named.take(self.limit as usize).collect())
    }

    fn labels(&self) -> Result<Vec<SearchSuggestion>> {
        let mut spec = self.spec.clone();
        let conditions = spec.conditions.as_mut();
        let chosen = conditions.map_or_default(|it| std::mem::take(&mut it.labels));
        let found = self
            .browse(&spec)?
            .common_facets(FacetKind::Label, "", &[], 20)?;
        let named = found.into_iter().filter_map(|facet| {
            let mut labels = SceneLabel::ALL.into_iter();
            let label = labels.find(|label| (*label as u8).to_string() == facet.native)?;
            let names = label.names();
            (!chosen.contains(&label) && self.is_called(names)).then(|| SearchSuggestion {
                label: Some(label),
                ..suggestion(SuggestionAxis::Label, names[0].into(), facet.photos)
            })
        });
        Ok(named.take(self.limit as usize).collect())
    }
}
