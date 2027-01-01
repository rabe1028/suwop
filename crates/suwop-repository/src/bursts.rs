use crate::{ReadTx, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BurstPhoto {
    pub id: i64,
    pub represents: bool,
}

impl ReadTx<'_> {
    /// The photos that were taken in one burst with this one, which is among them. Bursts are
    /// rare, so their identifiers have no index and only a photo of one pays for the search.
    pub fn burst(&self, photo: i64) -> Result<Vec<BurstPhoto>> {
        self.db
            .prepare_cached(
                "WITH shown AS (
                     SELECT a.scope_id AS scope, json_extract(m.body,'$.burstID') AS burst
                     FROM asset a JOIN asset_metadata m ON m.asset_pk=a.pk
                     WHERE a.photo_id=? AND burst IS NOT NULL ORDER BY a.pk LIMIT 1)
                 SELECT a.photo_id, max(coalesce(json_extract(m.body,'$.representsBurst'),0))
                 FROM shown CROSS JOIN asset_metadata m CROSS JOIN asset a ON a.pk=m.asset_pk
                 WHERE instr(m.body,json_quote(shown.burst))
                     AND json_extract(m.body,'$.burstID')=shown.burst
                     AND a.scope_id=shown.scope AND a.photo_id IS NOT NULL
                     AND a.eligible AND a.hard_blocks+a.soft_blocks+a.duplicate_in_scan=0
                 GROUP BY a.photo_id ORDER BY min(a.captured_at), min(a.name), a.photo_id",
            )?
            .query_map([photo], |row| {
                Ok(BurstPhoto {
                    id: row.get(0)?,
                    represents: row.get(1)?,
                })
            })?
            .map(|photo| Ok(photo?))
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/unit/bursts.rs"]
mod tests;
