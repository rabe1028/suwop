#[path = "fixtures/catalog.rs"]
mod fixture;
#[path = "fixtures/v5.rs"]
mod v5;

use serde_json::{Value, json};
use suwop_core::{
    albums::{
        AlbumDateOrder, AlbumKey, AlbumPermissions, AlbumSnapshot, CollectionAbility,
        CollectionKind, StoredAlbum, StoredCollection,
    },
    app::SavedLibrary,
    domain::{
        AppleVisibility, FileSignature, Provider, ScanAccess, TransferIntent, TransferPhase,
        TransferReceipt,
    },
    trash::{TrashIdentity, TrashItem, TrashSnapshot},
};
use suwop_local_store::Store;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn mixed_library() -> SavedLibrary {
    let mut library = fixture::state(3);
    let snapshot = &mut library.snapshots[0];
    snapshot.scanned_at = Some(1.234_567_890_123_456_7);
    let a = snapshot.assets[0].clone();
    let mut b = snapshot.assets[1].clone();
    b.apple_visibility = AppleVisibility::Hidden;
    b.longitude = Some(-0.0);
    let mut duplicate = a.clone();
    duplicate.revision = "longer second occurrence".into();
    snapshot.assets = vec![b.clone(), a.clone(), duplicate.clone(), b.clone()];
    let mut second = snapshot.clone();
    second.access = ScanAccess::Unavailable;
    second.assets.reverse();
    let mut third = snapshot.clone();
    third.provider = Provider::Amazon;
    third.assets.clear();
    library.snapshots.extend([second, third]);
    let receipt = TransferReceipt {
        id: "receipt".into(),
        created_at: 10.75,
        phase: TransferPhase::DeletingSource,
        intent: TransferIntent::Move,
        source: vec![b.clone(), duplicate.clone(), b.clone()],
        destination: vec![a.clone(), duplicate],
        destination_provider: Provider::Immich,
        destination_scope: "destination".into(),
        signatures: [FileSignature {
            sha256: "a".repeat(64),
            bytes: 24,
        }]
        .into(),
    };
    library.receipts = vec![receipt.clone(), receipt];
    let album = AlbumKey {
        provider: Provider::Apple,
        scope: "test".into(),
        album_id: "album".into(),
    };
    let folder = AlbumKey {
        album_id: "folder".into(),
        ..album.clone()
    };
    let parent = AlbumKey {
        album_id: "parent".into(),
        ..album.clone()
    };
    let albums = AlbumSnapshot {
        provider: Provider::Apple,
        scope: "test".into(),
        access: ScanAccess::Limited,
        albums: vec![StoredAlbum {
            key: album.clone(),
            title: "album title".into(),
            members: vec![b.key.clone(), a.key.clone(), b.key.clone()],
            permissions: AlbumPermissions {
                add: true,
                ..AlbumPermissions::default()
            },
        }],
        collections: vec![StoredCollection {
            key: folder,
            title: "folder title".into(),
            kind: CollectionKind::Folder,
            parent: Some(parent),
            children: vec![album.clone(), album],
            abilities: vec![CollectionAbility::DateOrder],
            date_order: Some(AlbumDateOrder::Desc),
            explanation: Some("Open in Photos to edit".into()),
            external_url: Some("https://example.invalid/album".into()),
        }],
    };
    library.albums = vec![albums.clone(), albums];
    let trashed = TrashItem {
        asset: a.clone(),
        identity: TrashIdentity {
            key: a.key,
            name: a.name,
            checksum: "b".repeat(40),
            media_type: "IMAGE".into(),
            created_at: "created".into(),
            modified_at: "modified".into(),
            live_photo_video_id: Some("companion".into()),
        },
    };
    library.trash = Some(TrashSnapshot {
        scope: "destination".into(),
        items: vec![trashed.clone(), trashed],
        verified: true,
    });
    library.retired_credentials = vec!["credential".into()];
    library
}

#[test]
fn both_reads_preserve_order_duplicates_and_all_durable_fields() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = mixed_library();
    for pass in 0..2 {
        store.persist(&library)?;
        drop(store);
        store = Store::open(root.path())?;
        let expected = serde_json::to_value(&library)?;
        assert_eq!(
            serde_json::to_value(store.read()?.ok_or("missing state")?)?,
            expected
        );
        assert_eq!(
            serde_json::to_value(store.read_versioned()?.state.ok_or("missing state")?)?,
            expected
        );
        assert_eq!(pass, usize::from(library.trash.is_none()));
        library.snapshots.remove(0);
        library.receipts.truncate(1);
        library.albums[0].albums[0].members.swap_remove(0);
        library.albums[0].collections.clear();
        library.trash = None;
    }
    Ok(())
}

#[test]
fn stored_journal_matches_saved_library_serde_except_for_split_contents() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut state = mixed_library();
    state.metadata_intent_holds = vec![state.snapshots[0].assets[0].key.clone()];
    store.persist(&state)?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let raw: String = db.query_row("SELECT journal FROM library_state", [], |row| row.get(0))?;
    let journal: Value = serde_json::from_str(&raw)?;
    let mut expected = serde_json::to_value(&state)?;
    for field in ["snapshots", "receipts", "albums"] {
        expected[field] = json!([]);
    }
    expected["trash"] = Value::Null;
    assert_eq!(journal, expected);
    Ok(())
}

#[test]
fn reads_reject_invalid_split_placeholders_and_incomplete_inventory() -> Result {
    for sql in [
        "UPDATE library_state SET journal=json_set(journal,'$.snapshots',json('[{}]'))",
        "UPDATE catalog_rows SET json=json_set(json,'$.assets',json('[{}]')) WHERE section=0",
        "UPDATE catalog_rows SET json=json_remove(json,'$.children') WHERE section=2 AND branch=2 AND item_slot=0",
        "DELETE FROM snapshot_assets WHERE snapshot=0",
    ] {
        let root = tempfile::tempdir()?;
        let mut store = Store::open(root.path())?;
        store.persist(&mixed_library())?;
        let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
        assert!(db.execute(sql, [])? > 0, "{sql}");
        assert!(store.read().is_err(), "{sql}");
        assert!(store.read_versioned().is_err(), "{sql}");
    }
    Ok(())
}

#[test]
fn only_the_changed_inventory_and_membership_slots_are_written() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = mixed_library();
    store.persist(&library)?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    db.execute_batch(
        "
        CREATE TABLE writes(section INTEGER, branch INTEGER, slot INTEGER);
        CREATE TRIGGER observe_catalog_update AFTER UPDATE ON catalog_rows BEGIN
          INSERT INTO writes VALUES(new.section,new.branch,new.item_slot);
        END;
        CREATE TRIGGER observe_inventory_update AFTER UPDATE ON snapshot_assets BEGIN
          INSERT INTO writes VALUES(0,0,new.occurrence);
        END;
        CREATE TRIGGER unexpected_catalog_insert AFTER INSERT ON catalog_rows BEGIN
          SELECT RAISE(ABORT,'unexpected insertion');
        END;
        CREATE TRIGGER unexpected_catalog_delete AFTER DELETE ON catalog_rows BEGIN
          SELECT RAISE(ABORT,'unexpected deletion');
        END;",
    )?;
    store.persist(&library)?;
    assert_eq!(
        db.query_row("SELECT count(*) FROM writes", [], |row| row
            .get::<_, i64>(0))?,
        0
    );
    library.snapshots[0].assets[2].name.push_str(" longer");
    library.albums[0].albums[0].members[0]
        .asset_id
        .push_str("-different");
    store.persist(&library)?;
    let writes = db
        .prepare("SELECT section,branch,slot FROM writes ORDER BY section")?
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(writes, [(0, 0, 1), (2, 1, 1)]);
    Ok(())
}

#[test]
fn matching_revision_expires_after_identical_and_aba_writes_but_not_failed_writes() -> Result {
    let root = tempfile::tempdir()?;
    let mut reader = Store::open(root.path())?;
    let mut writer = Store::open(root.path())?;
    let absent = reader.read_versioned()?;
    let a = fixture::state(2);
    assert!(writer.persist_if_current(&absent.revision, &a)?);
    assert!(!reader.persist_if_current(&absent.revision, &a)?);
    let first = reader.read_versioned()?.revision;
    assert_eq!(reader.read_versioned()?.revision, first);
    writer.persist(&a)?;
    assert!(!reader.persist_if_current(&first, &a)?);
    let second = reader.read_versioned()?.revision;
    let mut b = a.clone();
    b.snapshots[0].assets[0].revision = "different".into();
    writer.persist(&b)?;
    writer.persist(&a)?;
    assert!(!reader.persist_if_current(&second, &b)?);
    let third = reader.read_versioned()?.revision;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    db.execute_batch("CREATE TRIGGER refuse_update BEFORE UPDATE ON assets BEGIN SELECT RAISE(ABORT,'refuse'); END;")?;
    assert!(writer.persist(&b).is_err());
    let after = reader.read_versioned()?;
    assert_eq!(after.revision, third);
    assert_eq!(
        serde_json::to_value(after.state)?,
        serde_json::to_value(&a)?
    );
    db.execute_batch("DROP TRIGGER refuse_update;")?;
    assert!(writer.persist_if_current(&third, &b)?);
    Ok(())
}

#[test]
fn current_v5_blob_upgrades_once_without_losing_inventories_journals_or_jobs() -> Result {
    let root = tempfile::tempdir()?;
    let library = mixed_library();
    let raw = serde_json::to_string(&library)?;
    let v5 = v5::write_blob(root.path(), &raw)?;
    let asset = &library.snapshots[0].assets[2];
    let json = serde_json::to_string(asset)?;
    let id = suwop_core::domain::hex(&<sha2::Sha256 as sha2::Digest>::digest(serde_json::to_vec(
        &asset.key,
    )?));
    v5.execute(
        "INSERT INTO assets VALUES(?1,?2,?3)",
        rusqlite::params![id, asset.revision, json],
    )?;
    v5.execute(
        "INSERT INTO analysis_asset_keys VALUES(?1,?2)",
        rusqlite::params![id, serde_json::to_string(&asset.key)?],
    )?;
    v5.execute(
        "INSERT INTO models VALUES('fixture',?1,NULL,1)",
        [serde_json::to_string(&fixture::model())?],
    )?;
    v5.execute(
        "INSERT INTO generations VALUES(1,'fixture','{}',2,'building',NULL)",
        [],
    )?;
    v5.execute(
        "INSERT INTO jobs(generation,asset,revision,state) VALUES(1,?1,?2,'awaiting')",
        rusqlite::params![id, asset.revision],
    )?;
    let old_revision = format!(
        "row:{}",
        suwop_core::domain::hex(&<sha2::Sha256 as sha2::Digest>::digest(raw))
    );
    let mut first = Store::open(root.path())?;
    let initial = first.read_versioned()?;
    assert!(!first.persist_if_current(&old_revision, &library)?);
    assert_eq!(
        serde_json::to_value(initial.state)?,
        serde_json::to_value(&library)?
    );
    let mut second = Store::open(root.path())?;
    assert_eq!(second.read_versioned()?.revision, initial.revision);
    assert_eq!(
        v5.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
        6
    );
    assert!(
        v5.query_row("SELECT library_state.json FROM library_state", [], |row| {
            row.get::<_, String>(0)
        })
        .is_err()
    );
    assert_eq!(
        v5.query_row("SELECT json_array(count(*),min(id)) FROM jobs", [], |row| {
            row.get::<_, String>(0)
        })?,
        json!([1, 1]).to_string()
    );
    v5.execute_batch(
        "CREATE TRIGGER unexpected_migrated_asset_update BEFORE UPDATE ON snapshot_assets
         BEGIN SELECT RAISE(ABORT,'unexpected migrated inventory write'); END;",
    )?;
    second.persist(&library)?;
    Ok(())
}

#[test]
fn inserting_and_removing_a_first_photo_does_not_rewrite_shifted_inventory() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = fixture::state(200);
    store.persist(&library)?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    db.execute_batch(
        "
        CREATE TABLE writes(kind TEXT);
        CREATE TRIGGER observe_inventory_insert AFTER INSERT ON snapshot_assets BEGIN
          INSERT INTO writes VALUES('insert');
        END;
        CREATE TRIGGER observe_inventory_update AFTER UPDATE ON snapshot_assets BEGIN
          INSERT INTO writes VALUES('update');
        END;
        CREATE TRIGGER observe_inventory_delete AFTER DELETE ON snapshot_assets BEGIN
          INSERT INTO writes VALUES('delete');
        END;",
    )?;
    let mut new = library.snapshots[0].assets[0].clone();
    new.key.asset_id = "new-first".into();
    library.snapshots[0].assets.insert(0, new);
    store.persist(&library)?;
    assert_eq!(
        serde_json::to_value(store.read()?)?,
        serde_json::to_value(&library)?
    );
    library.snapshots[0].assets.remove(0);
    store.persist(&library)?;
    assert_eq!(
        serde_json::to_value(store.read()?)?,
        serde_json::to_value(&library)?
    );
    let writes = db
        .prepare("SELECT kind FROM writes ORDER BY kind")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(writes, ["delete", "insert", "update", "update"]);
    Ok(())
}

#[test]
fn asset_numeric_values_round_trip_without_rounding() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = fixture::state(1024);
    for (i, asset) in library.snapshots[0].assets.iter_mut().enumerate() {
        asset.captured_at = Some(f64::from_bits(0x41d0_0000_0000_0000 + i as u64));
    }
    store.persist(&library)?;
    let restored = store.read()?.ok_or("missing state")?;
    let expected = &library.snapshots[0].assets;
    let actual = &restored.snapshots[0].assets;
    assert_eq!(expected.len(), actual.len());
    for (expected, actual) in expected.iter().zip(actual) {
        assert_eq!(
            expected.captured_at.map(f64::to_bits),
            actual.captured_at.map(f64::to_bits)
        );
    }
    Ok(())
}
