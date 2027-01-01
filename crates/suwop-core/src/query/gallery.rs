use super::{
    BrowserOptions, Cursor, GalleryPage, Grouping, PhotoTile, PhotoTiles, PlaybackKind, Presence,
    PreviewRef, Result, StoreError, TilePage,
};
use crate::{
    browser::{OriginalMatchFilter, PhotoFilter, PhotoSort},
    search::Phrase,
    session::SessionSnapshot,
};
use sha2::{Digest, Sha256};
use suwop_repository::{
    ReadTx,
    browse::{Browse, Criteria, Order, Seek, Tile},
    search::Term,
};

impl From<Seek> for Cursor {
    fn from(s: Seek) -> Self {
        Self {
            id: s.id,
            ordinal: s.ordinal,
            name: s.name,
            instant: s.instant,
        }
    }
}
impl From<&Cursor> for Seek {
    fn from(s: &Cursor) -> Self {
        Self {
            id: s.id,
            ordinal: s.ordinal,
            name: s.name.clone(),
            instant: s.instant,
        }
    }
}
impl PreviewRef {
    pub(super) fn new(key: crate::domain::AssetKey, revision: String) -> Self {
        let cache_id = crate::domain::hex(&Sha256::digest(
            serde_json::json!([key, revision]).to_string(),
        ));
        Self {
            key,
            cache_id,
            revision,
        }
    }
}
impl From<Tile> for PhotoTile {
    fn from(t: Tile) -> Self {
        Self {
            id: t.cursor.id,
            candidate: t.candidate,
            cursor: t.cursor.into(),
            preview: PreviewRef::new(t.key, t.revision),
            badges: t.badges,
            selected: t.selected,
            presence: t.presence,
            member_count: t.members,
            playback: match t.playback {
                1 => Some(PlaybackKind::Video),
                2 => Some(PlaybackKind::Live),
                _ => None,
            },
        }
    }
}

pub(super) fn browse<'a>(
    tx: &'a ReadTx<'a>,
    session: &SessionSnapshot,
    spec: &BrowserOptions,
    grouping: Grouping,
) -> Result<Browse<'a>> {
    let terms = super::search::phrases(tx, session, spec)?
        .into_iter()
        .map(Phrase::into_term)
        .collect();
    browse_terms(tx, session, spec, grouping, terms)
}

pub(super) fn browse_terms<'a>(
    tx: &'a ReadTx<'a>,
    session: &SessionSnapshot,
    spec: &BrowserOptions,
    grouping: Grouping,
    terms: Vec<Term>,
) -> Result<Browse<'a>> {
    use Presence::{Amazon, AppleOnly, Both, ImmichOnly, Multiple, Partial, Unverified};
    let allowed = (spec.original_match.is_some() || spec.presence.is_some()).then(|| {
        [
            Both, Multiple, Amazon, AppleOnly, ImmichOnly, Partial, Unverified,
        ]
        .into_iter()
        .filter(|p| {
            spec.presence.is_none_or(|v| v == *p)
                && match spec.original_match {
                    None => true,
                    Some(OriginalMatchFilter::MatchingCopies) => matches!(p, Both | Multiple),
                    Some(OriginalMatchFilter::NoMatch) => matches!(p, AppleOnly | ImmichOnly),
                    Some(OriginalMatchFilter::NeedsReview) => {
                        matches!(p, Amazon | Partial | Unverified)
                    }
                }
        })
        .collect()
    });
    let (require, exclude) = match spec.filter {
        PhotoFilter::All => (0, 0),
        PhotoFilter::Favorites => (1, 0),
        PhotoFilter::Photos => (0, 2),
        PhotoFilter::Videos => (2, 0),
        PhotoFilter::Live => (4, 0),
        PhotoFilter::Raw => (8, 0),
    };
    let choices = match &spec.conditions {
        Some(conditions) => conditions.choices(tx)?,
        None => vec![],
    };
    let (current, full) = super::masks(tx, session)?;
    let album = super::albums::resolve(tx, spec.source.as_ref(), session)?;
    let group = match &spec.source {
        Some(super::WindowSource::Records(group)) => Some(group.resolve()?),
        _ => None,
    };
    tx.browse(Criteria {
        album,
        group,
        apple_ok: session.apple_ok,
        current,
        full,
        allowed,
        require,
        exclude,
        provider: spec.provider,
        destination: spec
            .destination
            .as_ref()
            .map(|d| (d.provider, d.scope.clone())),
        terms,
        choices,
        descending: matches!(spec.sort, PhotoSort::Newest | PhotoSort::AddedNewest),
        order: match spec.sort {
            PhotoSort::Newest | PhotoSort::Oldest => Order::Taken,
            PhotoSort::AddedNewest | PhotoSort::AddedOldest => Order::Added,
            PhotoSort::Name => Order::Name,
        },
        album_newest_first: super::conditions::album_newest_first(spec),
        divisor: grouping.divisor(),
    })
}
impl GalleryPage {
    pub fn read(&self, tx: &ReadTx<'_>, session: &SessionSnapshot, seq: u64) -> Result<TilePage> {
        if self.skip >= 4096 || !(1..=512).contains(&self.limit) {
            return Err(StoreError::Invalid);
        }
        let b = browse(tx, session, &self.spec, self.grouping)?;
        let anchor = Seek::from(&self.anchor);
        if self.section.is_none()
            && let Some(page) = b.dated_page(&anchor, self.skip, self.limit)?
        {
            return Ok(TilePage {
                seq,
                tiles: b.window_tiles(&page)?.into_iter().map(Into::into).collect(),
            });
        }
        let mut ids = vec![];
        let mut skip = self.skip;
        b.visit(Some(&anchor), true, |day, s| {
            if self.grouping.key(day) != self.section {
                return false;
            }
            if skip > 0 {
                skip -= 1;
            } else {
                ids.push(s);
            }
            ids.len() < self.limit as usize
        })?;
        Ok(TilePage {
            seq,
            tiles: b.window_tiles(&ids)?.into_iter().map(Into::into).collect(),
        })
    }
}
impl PhotoTiles {
    pub fn read(&self, tx: &ReadTx<'_>, session: &SessionSnapshot, seq: u64) -> Result<TilePage> {
        if self.ids.len() > 512 {
            return Err(StoreError::Invalid);
        }
        let tiles = if let Some(spec) = &self.spec {
            let conditions = super::search::conditions(tx, session, spec)?;
            conditions.tiles(&conditions.matching(&self.ids)?)?
        } else {
            browse(tx, session, &BrowserOptions::default(), Grouping::All)?.tiles(&self.ids)?
        };
        Ok(TilePage {
            seq,
            tiles: tiles.into_iter().map(Into::into).collect(),
        })
    }
}
