use crate::{
    Result, WriteTx,
    model::{AssetKey, Provider},
};
use sha2::{Digest, Sha256};

/// Eight bytes keep the rows and indexes of a large library small.
pub(crate) fn digest(text: &str) -> i64 {
    let mut head = [0; 8];
    head.copy_from_slice(&Sha256::digest(text.as_bytes())[..8]);
    i64::from_be_bytes(head)
}
/// A limited scan can remove and later reinsert the same native key.
/// Exclusions, jobs and shard ownership follow this stable identity.
pub(crate) fn identity(key: &AssetKey) -> Result<Option<i64>> {
    if key.provider == Provider::Amazon {
        return Ok(None);
    }
    Ok(Some(digest(&serde_json::to_string(key)?)))
}

impl WriteTx<'_> {
    pub(crate) fn project(&self, pk: i64) -> Result<()> {
        let id: Option<i64> = self
            .db
            .prepare_cached(
                "UPDATE asset
             SET analysis_ready=analysis_id IS NOT NULL AND eligible AND
             hard_blocks+soft_blocks+duplicate_in_scan=0 AND EXISTS(SELECT 1
             FROM scope
             WHERE id=asset.scope_id AND (access<>2 OR EXISTS(SELECT 1
             FROM active_scan WHERE scope_id=scope.id)))
             WHERE pk=? RETURNING CASE WHEN EXISTS(SELECT 1 FROM models) THEN analysis_id END",
            )?
            .query_row([pk], |row| row.get(0))?;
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
