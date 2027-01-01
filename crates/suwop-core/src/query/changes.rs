use super::{Catalog, PhotoTiles, Result, StoreError, WindowDelta, WindowDeltaReply};
use crate::{
    browser::{PhotoFilter, PhotoSort},
    session::SessionSnapshot,
};
use suwop_repository::{ChangeSeq, Changes, PhotoId};

/// The flags behind the totals of a window: favorites, videos, Live Photos and RAW.
const COUNTED: u32 = 15;

impl WindowDelta {
    pub fn read(&self, catalog: &Catalog, session: &SessionSnapshot) -> Result<WindowDeltaReply> {
        use WindowDeltaReply::{Layout, Rows, Unchanged};
        if self.visible.len() > 512 {
            return Err(StoreError::Invalid);
        }
        let (seq, sets) = match catalog.changes_since(ChangeSeq(self.since)) {
            Changes::Reset(seq) => return Ok(Layout { seq: seq.0 }),
            Changes::Since(seq, sets) => (seq.0, sets),
        };
        if self.touches_layout(&sets) {
            return Ok(Layout { seq });
        }
        if sets
            .iter()
            .all(|s| s.photos.is_empty() && s.selection_writes == 0)
        {
            return Ok(Unchanged { seq });
        }
        let ids = self
            .visible
            .iter()
            .copied()
            .filter(|id| {
                sets.iter()
                    .any(|s| s.selection_writes != 0 || s.photos.contains(&PhotoId(*id)))
            })
            .collect();
        catalog.snapshot(|tx, now| {
            if now.0 != seq {
                return Ok(Layout { seq: now.0 });
            }
            let request = PhotoTiles { ids, spec: None };
            let tiles = request.read(tx, session, seq)?.tiles;
            let removed = request
                .ids
                .into_iter()
                .filter(|id| !tiles.iter().any(|t| t.id == *id))
                .collect();
            // A favorite can change outside the visible page. Publish the
            // aggregate from the same authorized snapshot as the badges.
            let counts = if sets.iter().any(|s| s.flags_changed & COUNTED != 0) {
                let browse = super::gallery::browse(tx, session, &self.spec, self.grouping)?;
                Some(browse.counts()?.into())
            } else {
                None
            };
            Ok(Rows {
                seq,
                tiles,
                removed,
                counts,
            })
        })
    }
    pub(super) fn touches_layout(&self, sets: &[suwop_repository::ChangeSet]) -> bool {
        let flags = match self.spec.filter {
            PhotoFilter::All => 0,
            PhotoFilter::Favorites => 1,
            PhotoFilter::Photos | PhotoFilter::Videos => 2,
            PhotoFilter::Live => 4,
            PhotoFilter::Raw => 8,
        };
        let conditions = self.spec.conditions.as_ref();
        let flags = flags | conditions.map_or(0, super::PhotoConditions::watched_flags);
        let without_album = conditions.is_some_and(|c| c.without_album == Some(true));
        let by_added = matches!(
            self.spec.sort,
            PhotoSort::AddedNewest | PhotoSort::AddedOldest
        );
        let searched = !self.spec.query.trim().is_empty();
        let filtered = self.spec.presence.is_some()
            || self.spec.original_match.is_some()
            || searched
            || conditions.is_some_and(super::PhotoConditions::needs_facets);
        sets.iter().any(|s| {
            (matches!(
                self.spec.source,
                Some(
                    super::WindowSource::Album(_)
                        | super::WindowSource::AlbumCandidates(_)
                        | super::WindowSource::Records(_)
                )
            ) && (s.album_writes != 0 || !s.photos.is_empty()))
                || s.scopes_changed
                || s.layout
                || s.overflow
                || i64::from(s.flags_changed) & flags != 0
                || by_added && s.added_writes != 0
                || filtered && !s.photos.is_empty()
                || (searched || without_album) && s.album_writes != 0
        })
    }
}
