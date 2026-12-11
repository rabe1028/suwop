ALTER TABLE library_state RENAME COLUMN json TO journal;
ALTER TABLE library_state ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK(typeof(revision)='integer' AND revision>0);
CREATE TABLE catalog_rows (
 section INTEGER NOT NULL, outer_slot INTEGER NOT NULL, branch INTEGER NOT NULL,
 inner_slot INTEGER NOT NULL, item_slot INTEGER NOT NULL, json TEXT NOT NULL,
 PRIMARY KEY(section,outer_slot,branch,inner_slot,item_slot)
) WITHOUT ROWID;

CREATE TABLE snapshot_assets (
 snapshot INTEGER NOT NULL, asset_key TEXT NOT NULL, occurrence INTEGER NOT NULL,
 prev_key TEXT NOT NULL, prev_occurrence INTEGER NOT NULL, json TEXT NOT NULL, projected_id TEXT,
 PRIMARY KEY(snapshot,asset_key,occurrence)
) WITHOUT ROWID;

CREATE INDEX jobs_retained_obsolete ON jobs(asset,revision)
 WHERE state='obsolete' AND shard IS NOT NULL;
DELETE FROM embedding_vectors WHERE job IN (SELECT id FROM jobs WHERE state='obsolete');
DELETE FROM analysis_asset_keys
 WHERE NOT EXISTS (SELECT 1 FROM assets a WHERE a.id=analysis_asset_keys.id)
 AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.asset=analysis_asset_keys.id AND j.shard IS NOT NULL);
CREATE TRIGGER retire_detached_analysis_key AFTER UPDATE OF shard ON jobs
 WHEN OLD.shard IS NOT NULL AND NEW.shard IS NULL BEGIN
 DELETE FROM analysis_asset_keys WHERE id=OLD.asset
 AND NOT EXISTS (SELECT 1 FROM assets WHERE id=OLD.asset)
 AND NOT EXISTS (SELECT 1 FROM jobs WHERE asset=OLD.asset AND shard IS NOT NULL);
END;
CREATE TRIGGER retire_deleted_analysis_key AFTER DELETE ON jobs
 WHEN OLD.shard IS NOT NULL BEGIN
 DELETE FROM analysis_asset_keys WHERE id=OLD.asset
 AND NOT EXISTS (SELECT 1 FROM assets WHERE id=OLD.asset)
 AND NOT EXISTS (SELECT 1 FROM jobs WHERE asset=OLD.asset AND shard IS NOT NULL);
END;
PRAGMA user_version=6;
