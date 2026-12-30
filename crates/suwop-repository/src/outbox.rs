use crate::{Result, WriteTx};
use rusqlite::params;
use suwop_domain::{analysis_target::AnalysisCandidate, operability::Blocks};

impl WriteTx<'_> {
    pub(crate) fn project(&self, pk: i64) -> Result<()> {
        let candidate = self
            .db
            .prepare_cached(
                "SELECT s.provider, a.eligible, a.hard_blocks, a.soft_blocks,
             a.operate_blocks, a.duplicate_in_scan, s.access,
             EXISTS(SELECT 1 FROM active_scan WHERE scope_id=s.id)
             FROM asset a JOIN scope s ON s.id=a.scope_id WHERE a.pk=?",
            )?
            .query_row([pk], |row| {
                Ok(AnalysisCandidate {
                    provider: crate::assets::provider(row.get(0)?)?,
                    eligible: row.get(1)?,
                    blocks: Blocks {
                        hard: row.get(2)?,
                        soft: row.get(3)?,
                        operate: row.get(4)?,
                    },
                    duplicate_in_scan: row.get(5)?,
                    library: crate::scan::access(row.get(6)?)?,
                    scanning: row.get(7)?,
                })
            })?;
        let id: Option<i64> = self
            .db
            .prepare_cached(
                "UPDATE asset SET analysis_ready=? WHERE pk=?
             RETURNING CASE WHEN EXISTS(SELECT 1 FROM models) THEN analysis_id END",
            )?
            .query_row(params![candidate.analyzable(), pk], |row| row.get(0))?;
        let Some(id) = id else {
            return Ok(());
        };
        self.obsolete(id)?;
        self.db
            .prepare_cached(
                "INSERT OR IGNORE INTO jobs(generation, scope_id, asset, revision, state) SELECT
             m.latest, a.scope_id, a.analysis_id, a.analysis_revision,'awaiting'
             FROM models m CROSS JOIN asset a
             WHERE a.pk=? AND a.analysis_ready",
            )?
            .execute([pk])?;
        self.db
            .prepare_cached(
                "UPDATE jobs SET state='awaiting', shard=NULL, reason=NULL, scope_id=a.scope_id
             FROM asset a WHERE a.pk=? AND a.analysis_ready AND jobs.asset=a.analysis_id
             AND jobs.revision=a.analysis_revision AND jobs.state='obsolete'
             AND jobs.generation IN (SELECT latest FROM models)",
            )?
            .execute([pk])?;
        self.db
            .prepare_cached(
                "UPDATE generations SET state='building'
             WHERE id IN (SELECT generation FROM jobs
             WHERE asset=? AND state IN ('awaiting','queued')) AND state='ready'",
            )?
            .execute([id])?;
        Ok(())
    }
    pub(crate) fn obsolete(&self, id: i64) -> Result<()> {
        self.db
            .prepare_cached(
                "UPDATE jobs SET state='obsolete'
             WHERE asset=? AND state NOT IN ('obsolete','skipped') AND NOT EXISTS(SELECT
             1 FROM asset
             WHERE analysis_id=jobs.asset AND analysis_revision=jobs.revision
             AND analysis_ready)",
            )?
            .execute([id])?;
        Ok(())
    }
    pub(crate) fn detach_forgotten(&self, scope: i64) -> Result<()> {
        self.db.execute(
            "UPDATE jobs SET shard=NULL
             WHERE scope_id=? AND state='obsolete' AND shard IS NOT NULL",
            [scope],
        )?;
        Ok(())
    }
    pub(crate) fn detach_confirmed_removed(&self, scope: i64) -> Result<()> {
        self.db.execute(
            "UPDATE jobs SET shard=NULL
             WHERE state='obsolete' AND shard IS NOT NULL AND scope_id=?1
             AND EXISTS(SELECT 1 FROM scope
             WHERE id=?1 AND access=0 AND scanned_at IS NOT NULL)
             AND NOT EXISTS(SELECT 1 FROM asset
             WHERE analysis_id=jobs.asset AND analysis_revision=jobs.revision)",
            [scope],
        )?;
        Ok(())
    }
}
