CREATE TABLE scope (
	id INTEGER PRIMARY KEY,
	bit INTEGER NOT NULL UNIQUE CHECK(bit BETWEEN 0 AND 62),
	provider INTEGER NOT NULL CHECK(provider IN (0,1,2)),
	name TEXT NOT NULL,
	access INTEGER NOT NULL,
	scanned_at REAL,
	incomplete_assets INTEGER NOT NULL DEFAULT 0,
	change_token BLOB,
	UNIQUE(provider, name)
);

CREATE TABLE asset (
	pk INTEGER PRIMARY KEY AUTOINCREMENT,
	scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE,
	native_id TEXT NOT NULL,
	revision TEXT NOT NULL,
	name TEXT NOT NULL,
	captured_at REAL, modified_at REAL,
	is_favorite INTEGER NOT NULL,
	latitude REAL, longitude REAL,
	inventory_complete INTEGER NOT NULL, is_offline INTEGER NOT NULL,
	deletion_blockers TEXT NOT NULL DEFAULT '[]',
	apple_visibility INTEGER NOT NULL DEFAULT 0,
	immich_visibility INTEGER, immich_parent_revision TEXT,
	immich_stack INTEGER NOT NULL DEFAULT 0, stack_id TEXT, stack_primary TEXT, stack_count INTEGER,

	scan_hash INTEGER NOT NULL,
	fingerprints_complete INTEGER NOT NULL,
	content_signature BLOB,
	geo_cell INTEGER,
	duplicate_in_scan INTEGER NOT NULL DEFAULT 0,
	hard_blocks INTEGER NOT NULL DEFAULT 0,
	soft_blocks INTEGER NOT NULL DEFAULT 0,
	operate_blocks INTEGER NOT NULL DEFAULT 0,
	eligible INTEGER NOT NULL,
	photo_id INTEGER,
	analysis_id INTEGER, analysis_revision INTEGER,
	analysis_ready INTEGER NOT NULL DEFAULT 0,
	UNIQUE(scope_id, native_id)
);
CREATE INDEX asset_scope ON asset(scope_id, pk);
CREATE INDEX asset_photo ON asset(photo_id) WHERE photo_id IS NOT NULL;
CREATE INDEX asset_stack ON asset(scope_id, stack_id) WHERE stack_id IS NOT NULL;
CREATE INDEX asset_signature ON asset(content_signature) WHERE content_signature IS NOT NULL;
CREATE INDEX asset_geo ON asset(geo_cell) WHERE geo_cell IS NOT NULL;
CREATE INDEX asset_captured ON asset(captured_at DESC) WHERE captured_at IS NOT NULL;
CREATE INDEX asset_analysis ON asset(analysis_id) WHERE analysis_id IS NOT NULL;

CREATE TABLE asset_resource (
	asset_pk INTEGER NOT NULL REFERENCES asset(pk) ON DELETE CASCADE,
	ordinal INTEGER NOT NULL,
	native_id TEXT NOT NULL, name TEXT NOT NULL, role INTEGER NOT NULL,
	sha1 BLOB, bytes INTEGER,
	name_key TEXT,
	instant_bits INTEGER,
	PRIMARY KEY(asset_pk, ordinal)
) WITHOUT ROWID;
CREATE INDEX resource_sha1 ON asset_resource(sha1, asset_pk) WHERE sha1 IS NOT NULL AND role <> 4;
CREATE INDEX resource_name ON asset_resource(name_key DESC, instant_bits DESC, asset_pk DESC) WHERE name_key IS NOT NULL;

-- What a provider says about a photo, for browsing and search only.
CREATE TABLE asset_metadata (asset_pk INTEGER PRIMARY KEY REFERENCES asset(pk) ON DELETE CASCADE,
	body TEXT NOT NULL);
-- Written only in the app, for a library that cannot store it. Keyed like an analysis.
CREATE TABLE app_description (asset INTEGER PRIMARY KEY,
	scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE, body TEXT NOT NULL);
-- A row for another revision or version counts as not analyzed yet.
CREATE TABLE insight (
	asset INTEGER NOT NULL, kind INTEGER NOT NULL,
	revision INTEGER NOT NULL, version INTEGER NOT NULL,
	scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE,
	failed INTEGER NOT NULL, body TEXT NOT NULL,
	PRIMARY KEY(asset, kind)
);
CREATE TABLE facet (
	id INTEGER PRIMARY KEY, kind INTEGER NOT NULL, scope_id INTEGER NOT NULL,
	native_id TEXT NOT NULL, name TEXT NOT NULL, folded TEXT NOT NULL,
	UNIQUE(kind, scope_id, native_id)
);
CREATE TABLE asset_facet (
	facet_id INTEGER NOT NULL REFERENCES facet(id) ON DELETE CASCADE,
	asset_pk INTEGER NOT NULL REFERENCES asset(pk) ON DELETE CASCADE,
	PRIMARY KEY(facet_id, asset_pk)
) WITHOUT ROWID;
CREATE INDEX asset_facets ON asset_facet(asset_pk);

CREATE TABLE photo (
	id INTEGER PRIMARY KEY,
	member_count INTEGER NOT NULL,
	ungated_members INTEGER NOT NULL,
	scope_mask INTEGER NOT NULL,
	presence_class INTEGER NOT NULL,
	preview_asset INTEGER NOT NULL,
	sort_instant REAL,
	local_day INTEGER,
	sort_name TEXT NOT NULL,
	flags INTEGER NOT NULL,
	ungated_flags INTEGER NOT NULL,
	playback INTEGER NOT NULL,
	added REAL,
	ungated_added REAL
);
CREATE INDEX photo_by_time ON photo(sort_instant DESC, id DESC, local_day, flags, ungated_flags, scope_mask, ungated_members, presence_class)
	WHERE sort_instant IS NOT NULL;
CREATE INDEX photo_undated ON photo(id, flags, ungated_flags, scope_mask, ungated_members, presence_class)
	WHERE sort_instant IS NULL;
CREATE INDEX photo_by_name ON photo(sort_name DESC, id DESC, local_day, flags, ungated_flags, scope_mask, ungated_members, presence_class);
CREATE INDEX photo_added ON photo(added DESC, id DESC, flags, scope_mask, presence_class) WHERE added IS NOT NULL;
CREATE INDEX photo_ungated_added ON photo(ungated_added DESC, id DESC, ungated_flags, scope_mask, ungated_members, presence_class)
	WHERE ungated_added IS NOT NULL;

CREATE TABLE photo_text (photo_id INTEGER PRIMARY KEY REFERENCES photo(id) ON DELETE CASCADE,
	text TEXT NOT NULL,
	ungated_text TEXT,
	contents TEXT,
	ungated_contents TEXT);
CREATE TABLE photo_stat (gated INTEGER PRIMARY KEY CHECK(gated IN (0,1)),
	total INTEGER NOT NULL, favorites INTEGER NOT NULL, videos INTEGER NOT NULL, live INTEGER NOT NULL, raw INTEGER NOT NULL);

CREATE TABLE fence (
	provider INTEGER NOT NULL, scope TEXT NOT NULL, native_id TEXT NOT NULL,
	kind INTEGER NOT NULL,
	owner TEXT NOT NULL,
	session INTEGER NOT NULL,
	witness BLOB,
	satisfied INTEGER NOT NULL DEFAULT 1,
	PRIMARY KEY(provider, scope, native_id, kind, owner)
) WITHOUT ROWID;
CREATE INDEX fence_session ON fence(session) WHERE session=1;
CREATE INDEX fence_record ON fence(owner);
CREATE INDEX fence_owner ON fence(kind, owner);

CREATE TABLE receipt (
	id TEXT PRIMARY KEY, created_at REAL NOT NULL,
	phase INTEGER NOT NULL, intent INTEGER NOT NULL,
	destination_provider INTEGER NOT NULL, destination_scope TEXT NOT NULL,
	rev INTEGER NOT NULL DEFAULT 1,
	attempt_id BLOB UNIQUE,
	body TEXT NOT NULL, CHECK(phase NOT IN (0,2) OR length(attempt_id)=16 AND attempt_id IS NOT NULL)
) WITHOUT ROWID;
CREATE INDEX receipt_open ON receipt(phase) WHERE phase IN (0, 2, 4);
CREATE INDEX receipt_recent ON receipt(created_at, id);
CREATE TABLE receipt_member (
	receipt_id TEXT NOT NULL REFERENCES receipt(id) ON DELETE CASCADE,
	side INTEGER NOT NULL,
	provider INTEGER NOT NULL, scope TEXT NOT NULL, native_id TEXT NOT NULL,
	checksums BLOB NOT NULL,
	PRIMARY KEY(receipt_id, side, provider, scope, native_id)
) WITHOUT ROWID;
CREATE INDEX receipt_member_key ON receipt_member(provider, scope, native_id);

CREATE TABLE journal (
	family INTEGER NOT NULL,
	id TEXT NOT NULL,
	ordinal INTEGER NOT NULL,
	phase INTEGER NOT NULL,
	rev INTEGER NOT NULL DEFAULT 1,
	attempt_id BLOB UNIQUE NOT NULL CHECK(length(attempt_id)=16),
	body TEXT NOT NULL,
	recovery_phase INTEGER, recovery_body TEXT,
	PRIMARY KEY(family, id)
) WITHOUT ROWID;
CREATE UNIQUE INDEX journal_order ON journal(family, ordinal);
CREATE INDEX journal_active ON journal(family,phase) WHERE recovery_phase IS NOT NULL;
CREATE INDEX journal_phase ON journal(family, phase);
CREATE TABLE journal_name (name TEXT PRIMARY KEY, family INTEGER NOT NULL, id TEXT NOT NULL) WITHOUT ROWID;
CREATE INDEX journal_names ON journal_name(family,id);
CREATE TABLE journal_ref (family INTEGER NOT NULL, id TEXT NOT NULL, kind INTEGER NOT NULL, target TEXT NOT NULL,
	PRIMARY KEY(family, id, kind, target)) WITHOUT ROWID;
CREATE INDEX journal_ref_target ON journal_ref(target, kind);
CREATE UNIQUE INDEX journal_discharge ON journal_ref(target) WHERE kind = 0;

CREATE TABLE album_scope (scope_id INTEGER PRIMARY KEY REFERENCES scope(id) ON DELETE CASCADE,
	access INTEGER NOT NULL, collections TEXT NOT NULL);
CREATE TABLE album (
	id INTEGER PRIMARY KEY, scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE,
	native_id TEXT NOT NULL, ordinal INTEGER NOT NULL, title TEXT NOT NULL,
	title_key TEXT NOT NULL,
	kind TEXT,
	body TEXT NOT NULL,
	UNIQUE(scope_id, native_id)
);
CREATE INDEX album_by_name ON album(title_key, id);
CREATE TABLE album_member (
	album_id INTEGER NOT NULL REFERENCES album(id) ON DELETE CASCADE,
	ordinal INTEGER NOT NULL, native_id TEXT NOT NULL,
	PRIMARY KEY(album_id, ordinal)
) WITHOUT ROWID;
CREATE INDEX album_member_asset ON album_member(native_id, album_id);

CREATE TABLE trash_item (scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE,
	native_id TEXT NOT NULL, ordinal INTEGER NOT NULL, body TEXT NOT NULL,
	PRIMARY KEY(scope_id, native_id)) WITHOUT ROWID;
CREATE UNIQUE INDEX trash_order ON trash_item(scope_id, ordinal);

CREATE TABLE connection (kind INTEGER NOT NULL, id TEXT NOT NULL, ordinal INTEGER NOT NULL, body TEXT NOT NULL,
	PRIMARY KEY(kind, id)) WITHOUT ROWID;
CREATE TABLE kv (key TEXT PRIMARY KEY, rev INTEGER NOT NULL DEFAULT 1, body TEXT NOT NULL) WITHOUT ROWID;

CREATE TABLE selection (asset_pk INTEGER PRIMARY KEY REFERENCES asset(pk) ON DELETE CASCADE);
CREATE TABLE preview_preference (asset_pk INTEGER PRIMARY KEY REFERENCES asset(pk) ON DELETE CASCADE);
CREATE TABLE presentation_grant (asset_pk INTEGER PRIMARY KEY REFERENCES asset(pk) ON DELETE CASCADE);
CREATE TABLE scan_seen (scope_id INTEGER NOT NULL, asset_pk INTEGER NOT NULL, PRIMARY KEY(scope_id, asset_pk)) WITHOUT ROWID;

CREATE TABLE models (id TEXT PRIMARY KEY, json TEXT NOT NULL, active INTEGER, latest INTEGER NOT NULL);
CREATE TABLE generations (
 id INTEGER PRIMARY KEY AUTOINCREMENT, model TEXT NOT NULL REFERENCES models(id),
 budget TEXT NOT NULL, batch_rows INTEGER NOT NULL, state TEXT NOT NULL, error TEXT
);
CREATE TABLE jobs (
 id INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL REFERENCES generations(id),
 scope_id INTEGER NOT NULL, asset INTEGER NOT NULL, revision INTEGER NOT NULL,
 state TEXT NOT NULL, shard INTEGER, reason TEXT
);
CREATE UNIQUE INDEX jobs_asset ON jobs(asset,revision,generation);
CREATE INDEX jobs_work ON jobs(generation,state);
CREATE TABLE shards (
 id INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL REFERENCES generations(id),
 state TEXT NOT NULL
);
CREATE TABLE embedding_vectors (
 job INTEGER PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE, vector BLOB NOT NULL
);
CREATE INDEX jobs_shard ON jobs(shard,state);
CREATE TABLE inference_runs (model TEXT PRIMARY KEY REFERENCES models(id), state TEXT NOT NULL, budget INTEGER NOT NULL, error TEXT);
CREATE TABLE inference_selection (id INTEGER PRIMARY KEY CHECK(id=1), model TEXT NOT NULL);
CREATE TABLE index_vectors (
 job INTEGER PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
 shard INTEGER NOT NULL REFERENCES shards(id), scale REAL NOT NULL, codes BLOB NOT NULL
);
CREATE INDEX index_vectors_shard ON index_vectors(shard);
CREATE INDEX jobs_retained_obsolete ON jobs(scope_id)
 WHERE state='obsolete' AND shard IS NOT NULL;
CREATE INDEX jobs_detached_obsolete ON jobs(id)
 WHERE state='obsolete' AND shard IS NULL;
INSERT INTO photo_stat VALUES(0,0,0,0,0,0),(1,0,0,0,0,0);
CREATE TRIGGER count_photo_insert AFTER INSERT ON photo BEGIN
 UPDATE photo_stat SET total=total+1,
  favorites=favorites+((NEW.flags & 1) != 0),
  videos=videos+((NEW.flags & 2) != 0),
  live=live+((NEW.flags & 4) != 0),
  raw=raw+((NEW.flags & 8) != 0) WHERE gated=0;
 UPDATE photo_stat SET total=total+1,
  favorites=favorites+((NEW.ungated_flags & 1) != 0),
  videos=videos+((NEW.ungated_flags & 2) != 0),
  live=live+((NEW.ungated_flags & 4) != 0),
  raw=raw+((NEW.ungated_flags & 8) != 0) WHERE gated=1 AND NEW.ungated_members>0;
END;
CREATE TRIGGER incomplete_insert AFTER INSERT ON asset WHEN NEW.fingerprints_complete=0 BEGIN
 UPDATE scope SET incomplete_assets=incomplete_assets+1 WHERE id=NEW.scope_id;
END;
CREATE TRIGGER count_photo_delete AFTER DELETE ON photo BEGIN
 UPDATE photo_stat SET total=total-1,
  favorites=favorites-((OLD.flags & 1) != 0),
  videos=videos-((OLD.flags & 2) != 0),
  live=live-((OLD.flags & 4) != 0),
  raw=raw-((OLD.flags & 8) != 0) WHERE gated=0;
 UPDATE photo_stat SET total=total-1,
  favorites=favorites-((OLD.ungated_flags & 1) != 0),
  videos=videos-((OLD.ungated_flags & 2) != 0),
  live=live-((OLD.ungated_flags & 4) != 0),
  raw=raw-((OLD.ungated_flags & 8) != 0) WHERE gated=1 AND OLD.ungated_members>0;
END;
CREATE TRIGGER incomplete_delete AFTER DELETE ON asset WHEN OLD.fingerprints_complete=0 BEGIN
 UPDATE scope SET incomplete_assets=incomplete_assets-1 WHERE id=OLD.scope_id;
END;
CREATE TRIGGER incomplete_update AFTER UPDATE OF fingerprints_complete ON asset
WHEN OLD.fingerprints_complete<>NEW.fingerprints_complete BEGIN
 UPDATE scope SET incomplete_assets=incomplete_assets+OLD.fingerprints_complete-NEW.fingerprints_complete WHERE id=NEW.scope_id;
END;
