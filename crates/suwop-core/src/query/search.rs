use super::{
    AlbumSummary, AssetKey, BrowserOptions, Grouping, MediaKindTally, PhotoTile, PreviewRef,
    ReadTx, Result, SessionSnapshot, StoreError, albums, bounded, conditions::counted, gallery,
};
use crate::{
    browser::PhotoFilter,
    search::{self, Phrase},
};
use suwop_repository::browse::{Browse, Survey};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SemanticHits {
    pub model_key: String,
    pub vector: Vec<f32>,
    pub limit: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec: Option<BrowserOptions>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SemanticHit {
    pub asset: AssetKey,
    pub distance: f32,
    pub tile: PhotoTile,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchOutline {
    pub spec: BrowserOptions,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchOutlineReply {
    pub seq: u64,
    pub content: String,
    pub periods: Vec<SearchPeriod>,
    pub kinds: Vec<SearchKind>,
    pub albums: Vec<AlbumSummary>,
    /// Absent while nothing has counted them, as during a scan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<super::MediaKindCount>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<SearchFieldCount>>,
}
/// Where the words of a search were found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SearchField {
    Name,
    Description,
    Keyword,
    Person,
    Place,
    RecognizedText,
    Scene,
    Camera,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchFieldCount {
    pub field: SearchField,
    pub count: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchKind {
    pub filter: PhotoFilter,
    pub count: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchPeriod {
    pub phrase: String,
    pub count: u32,
    pub cover: PreviewRef,
}

pub(super) fn phrases(
    tx: &ReadTx<'_>,
    session: &SessionSnapshot,
    spec: &BrowserOptions,
) -> Result<Vec<Phrase>> {
    let mut phrases = search::interpret(&spec.query, spec.reference_day.and_then(search::day));
    if phrases.len() > search::MOST_PHRASES {
        return Err(StoreError::Invalid);
    }
    if phrases.iter().all(|phrase| phrase.album_words().is_none()) {
        return Ok(phrases);
    }
    let readable = albums::access(tx, session)?.readable;
    let titles: Vec<_> = tx
        .album_titles(session.apple_ok, readable)?
        .into_iter()
        .map(|(id, title)| (id, search::same_kana(&title)))
        .collect();
    for phrase in &mut phrases {
        if let Some(words) = phrase.album_words() {
            let named = titles.iter().filter(|(_, title)| title.contains(words));
            phrase.include_albums(named.map(|(id, _)| *id).collect());
        }
    }
    Ok(phrases)
}

/// Everything a search asks for except its content, which only a model compares.
pub(super) fn conditions<'a>(
    tx: &'a ReadTx<'a>,
    session: &SessionSnapshot,
    spec: &BrowserOptions,
) -> Result<Browse<'a>> {
    let terms = search::content(phrases(tx, session, spec)?).terms;
    gallery::browse_terms(tx, session, spec, Grouping::All, terms)
}

impl SemanticHits {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<SemanticHit>> {
        bounded(self.limit, 100)?;
        let everything = BrowserOptions::default();
        let spec = self.spec.as_ref().unwrap_or(&everything);
        let b = conditions(tx, s, spec)?;
        let mut hits = vec![];
        for (asset, distance, id) in b.nearest(&self.model_key, &self.vector, self.limit)? {
            if let Some(tile) = b.tiles(&[id])?.pop() {
                hits.push(SemanticHit {
                    asset,
                    distance,
                    tile: tile.into(),
                });
            }
        }
        Ok(hits)
    }
}

impl SearchOutline {
    const ALBUMS: u32 = 12;

    fn media(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        survey: &Survey,
    ) -> Result<Vec<super::MediaKindCount>> {
        let conditions = self.spec.conditions.as_ref();
        if conditions.is_some_and(super::PhotoConditions::chooses_kinds) {
            let spec = self.spec.clone();
            return MediaKindTally { spec }.counts(tx, session);
        }
        Ok(counted(&survey.flags, false))
    }

    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        seq: u64,
    ) -> Result<SearchOutlineReply> {
        let phrases = phrases(tx, s, &self.spec)?;
        let words = search::titles(&phrases);
        let narrowed = search::can_be_narrowed(&phrases);
        let terms = phrases.iter().cloned().map(Phrase::into_term).collect();
        let matches = gallery::browse_terms(tx, s, &self.spec, Grouping::All, terms)?;
        let (months, survey) = Months::of(&matches, narrowed)?;
        let media = survey.as_ref().map(|survey| self.media(tx, s, survey));
        let (periods, kinds) = if narrowed {
            let kinds = survey.as_ref().map_or_default(kinds);
            (months.periods(&matches)?, kinds)
        } else {
            Default::default()
        };
        Ok(SearchOutlineReply {
            seq,
            content: search::content(phrases).text,
            periods,
            kinds,
            media: media.transpose()?,
            fields: survey.map(|survey| fields(survey.fields)),
            albums: if words.is_empty() {
                vec![]
            } else {
                albums::titled(tx, s, Self::ALBUMS, |title| {
                    let title = search::same_kana(title);
                    words.iter().all(|word| title.contains(word))
                })?
            },
        })
    }
}

fn kinds(survey: &Survey) -> Vec<SearchKind> {
    use PhotoFilter::{Favorites, Live, Raw, Videos};
    let with = |bit| -> u32 {
        let flagged = survey.flags.iter().filter(|(flags, _)| flags & bit == bit);
        flagged.map(|(_, count)| count).sum()
    };
    [(Favorites, 1), (Videos, 2), (Live, 4), (Raw, 8)]
        .into_iter()
        .map(|(filter, bit)| (filter, with(bit)))
        .filter(|(_, count)| (1..with(0)).contains(count))
        .map(|(filter, count)| SearchKind { filter, count })
        .collect()
}

fn fields(counts: [u32; 8]) -> Vec<SearchFieldCount> {
    use SearchField::{Camera, Description, Keyword, Name, Person, Place, RecognizedText, Scene};
    [
        Name,
        Description,
        Keyword,
        Person,
        Place,
        RecognizedText,
        Scene,
        Camera,
    ]
    .into_iter()
    .zip(counts)
    .filter(|(_, count)| *count > 0)
    .map(|(field, count)| SearchFieldCount { field, count })
    .collect()
}

struct Months(std::collections::BTreeMap<i32, (u32, i64)>);

impl Months {
    const MOST_PERIODS: usize = 60;

    fn of(matches: &Browse<'_>, narrowed: bool) -> Result<(Self, Option<Survey>)> {
        let mut months = std::collections::BTreeMap::new();
        let mut last = None;
        let mut add = |day: i32, id: i64| {
            if !narrowed {
                return;
            }
            let month = day / 100;
            match &mut last {
                Some((previous, count, _)) if *previous == month => *count += 1,
                _ => {
                    if let Some((previous, count, cover)) = last.replace((month, 1, id)) {
                        months.entry(previous).or_insert((0, cover)).0 += count;
                    }
                }
            }
        };
        let survey = matches.survey(&mut add)?;
        if narrowed && survey.is_none() {
            matches.visit(None, true, |day, seek| {
                if let Some(day) = day {
                    add(day, seek.id);
                }
                true
            })?;
        }
        if let Some((month, count, cover)) = last {
            months.entry(month).or_insert((0, cover)).0 += count;
        }
        Ok((Self(months), survey))
    }

    fn years(&self) -> Self {
        let mut years = std::collections::BTreeMap::new();
        for (month, (count, cover)) in &self.0 {
            let year = years.entry(month / 100).or_insert((0, *cover));
            *year = (year.0 + count, *cover);
        }
        Self(years)
    }

    fn periods(self, matches: &Browse<'_>) -> Result<Vec<SearchPeriod>> {
        let years = self.years();
        let single_year = years.0.len() == 1;
        let periods = if single_year { self.0 } else { years.0 };
        if periods.len() < 2 {
            return Ok(vec![]);
        }
        let periods: Vec<_> = periods.into_iter().rev().take(Self::MOST_PERIODS).collect();
        let covers: Vec<_> = periods.iter().map(|(_, (_, cover))| *cover).collect();
        let mut tiles = matches.tiles(&covers)?.into_iter().peekable();
        let mut found = vec![];
        for (period, (count, cover)) in periods {
            if tiles.peek().is_some_and(|tile| tile.cursor.id == cover)
                && let Some(tile) = tiles.next()
            {
                found.push(SearchPeriod {
                    phrase: if single_year {
                        format!("{}月", period % 100)
                    } else {
                        format!("{period}年")
                    },
                    count,
                    cover: PhotoTile::from(tile).preview,
                });
            }
        }
        Ok(found)
    }
}
