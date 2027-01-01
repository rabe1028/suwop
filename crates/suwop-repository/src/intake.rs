//! Offers photos for analysis and keeps the findings beside the revision they belong to.
use crate::insight::{
    InsightKind, InsightOutcome, InsightPage, InsightProgress, InsightReceipt, InsightResult,
};
use crate::{ReadTx, Result, StoreError, WriteTx, assets};
use rusqlite::{OptionalExtension, params};

/// `?1` is the kind. Photos without a location have no place to look up.
const OFFERED: &str = "a.analysis_ready AND a.immich_visibility IS NOT 2
    AND (?1<>1 OR a.latitude IS NOT NULL AND a.longitude IS NOT NULL)";
const CURRENT: &str = "i.asset=a.analysis_id AND i.kind=?1
    AND i.revision=a.analysis_revision AND i.version=?2";

fn admitted(count: usize) -> Result<()> {
    if (1..=256).contains(&count) {
        Ok(())
    } else {
        Err(StoreError::Invalid)
    }
}

impl ReadTx<'_> {
    /// Photos that this version of the analysis has not looked at, in a stable order.
    pub fn pending_insights(
        &self,
        kind: InsightKind,
        version: u32,
        after: Option<i64>,
        limit: u32,
    ) -> Result<InsightPage> {
        admitted(limit as usize)?;
        let pks = self
            .db
            .prepare_cached(&format!(
                "SELECT a.pk FROM asset a WHERE a.pk>?3 AND {OFFERED}
                 AND NOT EXISTS(SELECT 1 FROM insight i WHERE {CURRENT}) ORDER BY a.pk LIMIT ?4"
            ))?
            .query_map(
                params![kind as i64, version, after.unwrap_or_default(), limit],
                |row| row.get(0),
            )?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(InsightPage {
            next: pks.last().copied().filter(|_| pks.len() == limit as usize),
            assets: pks
                .into_iter()
                .map(|pk| assets::load(self.db, pk))
                .collect::<Result<_>>()?,
        })
    }

    pub fn insight_progress(&self, kind: InsightKind, version: u32) -> Result<InsightProgress> {
        Ok(self
            .db
            .prepare_cached(&format!(
                "SELECT count(*)-count(i.asset), count(i.asset)-coalesce(sum(i.failed),0),
                     coalesce(sum(i.failed),0)
                 FROM asset a LEFT JOIN insight i ON {CURRENT} WHERE {OFFERED}"
            ))?
            .query_row(params![kind as i64, version], |row| {
                Ok(InsightProgress {
                    pending: row.get(0)?,
                    done: row.get(1)?,
                    failed: row.get(2)?,
                })
            })?)
    }
}

impl WriteTx<'_> {
    /// Drops a finding about a photo that changed or may no longer be analyzed. Searched texts
    /// and filters follow in the same commit.
    pub fn submit_insights(
        &mut self,
        version: u32,
        results: Vec<InsightResult>,
    ) -> Result<InsightReceipt> {
        admitted(results.len())?;
        let mut receipt = InsightReceipt { saved: 0, stale: 0 };
        for InsightResult {
            key,
            revision,
            outcome,
        } in results
        {
            let outcome = outcome.normalized();
            let kind = outcome.kind();
            let pk: Option<i64> = self
                .db
                .prepare_cached(&format!(
                    "SELECT a.pk FROM scope s JOIN asset a ON a.scope_id=s.id
                     WHERE s.provider=?2 AND s.name=?3 AND a.native_id=?4 AND a.revision=?5
                     AND {OFFERED}"
                ))?
                .query_row(
                    params![
                        kind as i64,
                        key.provider as i64,
                        key.scope,
                        key.asset_id,
                        revision
                    ],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(pk) = pk else {
                receipt.stale += 1;
                continue;
            };
            self.db
                .prepare_cached(
                    "INSERT OR REPLACE INTO insight
                     SELECT analysis_id,?,analysis_revision,?,scope_id,?,? FROM asset WHERE pk=?",
                )?
                .execute(params![
                    kind as i64,
                    version,
                    matches!(outcome, InsightOutcome::Failed { .. }),
                    serde_json::to_string(&outcome)?,
                    pk
                ])?;
            self.dirty.learned(pk);
            receipt.saved += 1;
        }
        Ok(receipt)
    }

    /// Offers failed photos again. Returns how many there were.
    pub fn retry_failed_insights(&mut self, kind: InsightKind) -> Result<u32> {
        let count = self
            .db
            .execute("DELETE FROM insight WHERE kind=? AND failed", [kind as i64])?;
        u32::try_from(count).map_err(|_| StoreError::Storage)
    }
}

#[cfg(test)]
#[path = "../tests/unit/intake.rs"]
mod tests;
