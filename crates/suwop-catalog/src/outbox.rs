use crate::{
    Result, WriteTx,
    model::{AssetKey, Provider},
};
use rusqlite::params;
use sha2::{Digest, Sha256};
impl WriteTx<'_> {
    pub(crate) fn project(&self, pk: i64, key: &AssetKey) -> Result<()> {
        if key.provider == Provider::Amazon {
            return Ok(());
        }
        let json = serde_json::to_string(key)?;
        // A limited scan can remove and later reinsert the same native key.
        // Use the stable identity for exclusions, jobs and shard ownership.
        let id = crate::model::hex(&Sha256::digest(json.as_bytes()));
        let previous: Option<String> = self
            .db
            .prepare_cached("SELECT analysis_id FROM asset WHERE pk=?")?
            .query_row([pk], |row| row.get(0))?;
        self.db
            .prepare_cached(
                "UPDATE asset
             SET analysis_id=CASE WHEN eligible AND
             hard_blocks+soft_blocks+duplicate_in_scan=0 AND EXISTS(SELECT 1
             FROM scope
             WHERE id=asset.scope_id AND (access<>2 OR EXISTS(SELECT 1
             FROM active_scan WHERE scope_id=scope.id))) THEN ? END WHERE pk=?",
            )?
            .execute(params![id, pk])?;
        self.db
            .prepare_cached(
                "INSERT OR IGNORE INTO analysis_asset_keys SELECT analysis_id, ?
             FROM asset WHERE pk=? AND analysis_id IS NOT NULL",
            )?
            .execute(params![json, pk])?;
        if let Some(previous) = previous.filter(|old| *old != id) {
            self.obsolete(&previous)?;
        }
        self.obsolete(&id)?;
        self.db
            .prepare_cached(
                "INSERT OR IGNORE INTO jobs(generation, asset, revision, state) SELECT
             m.latest, a.analysis_id, a.revision,'awaiting'
             FROM models m CROSS JOIN asset a
             WHERE a.pk=? AND a.analysis_id IS NOT NULL",
            )?
            .execute([pk])?;
        self.db
            .prepare_cached(
                "UPDATE jobs SET state='awaiting', shard=NULL, reason=NULL
             WHERE asset=? AND state='obsolete' AND generation IN (SELECT latest
             FROM models) AND revision=(SELECT revision FROM asset
             WHERE analysis_id=?1)",
            )?
            .execute([&id])?;
        self.db
            .prepare_cached(
                "UPDATE generations SET state='building'
             WHERE id IN (SELECT generation FROM jobs
             WHERE asset=? AND state IN ('awaiting','queued')) AND state='ready'",
            )?
            .execute([&id])?;
        Ok(())
    }
    pub(crate) fn obsolete(&self, id: &str) -> Result<()> {
        self.db
            .prepare_cached(
                "UPDATE jobs SET state='obsolete'
             WHERE asset=? AND state NOT IN ('obsolete','skipped') AND NOT EXISTS(SELECT
             1 FROM asset
             WHERE analysis_id=jobs.asset AND revision=jobs.revision)",
            )?
            .execute([id])?;
        self.db
            .prepare_cached(
                "DELETE FROM analysis_asset_keys
             WHERE id=? AND NOT EXISTS(SELECT 1 FROM asset
             WHERE analysis_id=?1) AND NOT EXISTS(SELECT 1 FROM jobs
             WHERE asset=?1 AND shard IS NOT NULL)",
            )?
            .execute([id])?;
        Ok(())
    }
    pub(crate) fn detach_confirmed_removed(&self, scope: i64) -> Result<()> {
        self.db.execute(
            "UPDATE jobs SET shard=NULL
             WHERE state='obsolete' AND shard IS NOT NULL AND EXISTS( SELECT 1
             FROM analysis_asset_keys k JOIN scope s ON s.id=?
             WHERE k.id=jobs.asset AND s.access=0 AND s.scanned_at IS NOT NULL AND
             json_extract(k.json,'$.scope')=s.name AND
             json_extract(k.json,'$.provider')=CASE s.provider WHEN 0 THEN 'apple' ELSE
             'immich' END AND NOT EXISTS(SELECT 1 FROM asset
             WHERE scope_id=s.id AND native_id=json_extract(k.json,'$.assetID') AND
             revision=jobs.revision))",
            [scope],
        )?;
        Ok(())
    }
}
