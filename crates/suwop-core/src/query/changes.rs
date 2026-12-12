use super::{Catalog, PhotoTiles, Result, StoreError, WindowDelta, WindowDeltaReply};
use crate::{browser::PhotoFilter, session::SessionSnapshot};
use suwop_catalog::{ChangeSeq, Changes, PhotoId};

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
        let flags = match self.spec.filter {
            PhotoFilter::All => 0,
            PhotoFilter::Favorites => 1,
            PhotoFilter::Photos | PhotoFilter::Videos => 2,
            PhotoFilter::Live => 4,
            PhotoFilter::Raw => 8,
        };
        let filtered = self.spec.presence.is_some()
            || self.spec.original_match.is_some()
            || !self.spec.query.trim().is_empty();
        if sets.iter().any(|s| {
            s.scopes_changed
                || s.layout
                || s.overflow
                || s.flags_changed & flags != 0
                || filtered && !s.photos.is_empty()
        }) {
            return Ok(Layout { seq });
        }
        if sets.iter().all(|s| s.photos.is_empty()) {
            return Ok(Unchanged { seq });
        }
        let ids = self
            .visible
            .iter()
            .copied()
            .filter(|id| sets.iter().any(|s| s.photos.contains(&PhotoId(*id))))
            .collect();
        catalog.snapshot(|tx, now| {
            if now.0 != seq {
                return Ok(Layout { seq: now.0 });
            }
            let request = PhotoTiles { ids };
            let tiles = request.read(tx, session, seq)?.tiles;
            let removed = request
                .ids
                .into_iter()
                .filter(|id| !tiles.iter().any(|t| t.id == *id))
                .collect();
            Ok(Rows {
                seq,
                tiles,
                removed,
            })
        })
    }
}
