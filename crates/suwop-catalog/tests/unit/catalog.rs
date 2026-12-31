use crate::{fixture::CatalogFixture, model::*, *};
use std::{collections::BTreeSet, sync::Arc};
type Test = std::result::Result<(), Box<dyn std::error::Error>>;

pub(crate) fn asset(p: Provider, id: usize) -> StoredAsset {
    let name = format!("image-{id}");
    StoredAsset {
        key: AssetKey {
            provider: p,
            scope: format!("{p:?}"),
            asset_id: id.to_string(),
        },
        name: name.clone(),
        captured_at: Some(1.),
        modified_at: None,
        is_favorite: false,
        resources: vec![PhotoResource {
            id: "r".into(),
            name,
            role: ResourceRole::Image,
            sha1: None,
            bytes: Some(12),
        }],
        apple_visibility: AppleVisibility::Visible,
        immich_visibility: None,
        immich_stack: ImmichStackState::Unknown,
        immich_stack_membership: None,
        immich_parent_revision: None,
        revision: "1".into(),
        latitude: None,
        longitude: None,
        inventory_complete: true,
        is_offline: false,
        deletion_blockers: vec![],
    }
}
pub(crate) fn snapshot(a: StoredAsset) -> LibrarySnapshot {
    LibrarySnapshot {
        provider: a.key.provider,
        scope: a.key.scope.clone(),
        access: ScanAccess::Full,
        scanned_at: Some(1.),
        assets: vec![a],
    }
}
pub(crate) fn put(tx: &mut WriteTx<'_>, a: &StoredAsset) -> Result<()> {
    let scope = tx.scope(a.key.provider, &a.key.scope)?;
    tx.upsert_assets(scope, std::slice::from_ref(a), Upsert::Verified)?;
    Ok(())
}
fn receipt(a: &StoredAsset, b: &StoredAsset) -> TransferReceipt {
    TransferReceipt {
        id: "r".into(),
        created_at: 0.,
        phase: TransferPhase::Copying,
        intent: TransferIntent::Copy,
        source: vec![a.clone()],
        destination: vec![b.clone()],
        destination_provider: b.key.provider,
        destination_scope: b.key.scope.clone(),
        signatures: BTreeSet::new(),
    }
}
fn oracle(
    tx: &ReadTx<'_>,
    assets: &[StoredAsset],
    hidden: &BTreeSet<AssetKey>,
    r: &TransferReceipt,
) -> Result<bool> {
    let mut snapshots = vec![];
    for p in [Provider::Apple, Provider::Immich] {
        let mut s = snapshot(asset(p, 0));
        s.assets = assets
            .iter()
            .filter(|a| a.key.provider == p && !hidden.contains(&a.key))
            .cloned()
            .collect();
        snapshots.push(s);
    }
    let expected = unify::photos(&snapshots, std::slice::from_ref(r));
    let mut ids = std::collections::BTreeMap::new();
    let mut rows=tx.db.prepare_cached("SELECT s.provider,a.native_id,a.pk,a.photo_id FROM asset a JOIN scope s ON s.id=a.scope_id")?;
    for row in rows.query_map([], |r| {
        Ok((
            (assets::provider(r.get(0)?)?, r.get::<_, String>(1)?),
            (r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?),
        ))
    })? {
        let (k, v) = row?;
        ids.insert(k, v);
    }
    if ids.len() != assets.len() {
        return Ok(false);
    }
    for group in expected {
        let mut members = vec![];
        for a in group.assets {
            let Some(pair) = ids.remove(&(a.key.provider, a.key.asset_id)) else {
                return Ok(false);
            };
            members.push(pair);
        }
        let id = members.iter().map(|v| v.0).min();
        if members.iter().any(|v| v.1 != id) {
            return Ok(false);
        }
    }
    if ids.len() != hidden.len()
        || hidden
            .iter()
            .any(|k| !matches!(ids.get(&(k.provider, k.asset_id.clone())), Some((_, None))))
    {
        return Ok(false);
    }
    tx.matches_rebuild()
}

#[test]
fn incremental_matches_whole_inventory() -> Test {
    for seed in 0..if cfg!(debug_assertions) { 4 } else { 1000 } {
        let c = Catalog::open_temp()?;
        let mut random = seed + 1u64;
        let mut assets = vec![
            asset(Provider::Apple, 0),
            asset(Provider::Immich, 1),
            asset(Provider::Immich, 2),
            asset(Provider::Apple, 3),
        ];
        for i in [1, 3] {
            assets[i].resources[0].sha1 = Some(format!("{i:040x}"));
        }
        let mut r = receipt(&assets[3], &assets[1]);
        let mut hidden = BTreeSet::new();
        c.write(|tx| {
            for a in &assets {
                put(tx, a)?;
            }
            tx.fixture_receipt(&r)
        })?;
        for step in 0..200 {
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let value = usize::try_from(random >> 32)?;
            let index = value % assets.len();
            let kind = if step < 3 { step } else { 3 + value / 17 % 11 };
            c.write(|tx| {
                match kind {
                    0 | 1 | 3 | 4 => {
                        let mut a = match kind {
                            0 => asset(Provider::Immich, 0),
                            1 => asset(Provider::Apple, 0),
                            3 => asset(Provider::Apple, step + 10),
                            _ => assets[index].clone(),
                        };
                        a.key.asset_id = format!("new-{step}");
                        put(tx, &a)?;
                        assets.push(a);
                    }
                    2 | 5 | 6 if assets.len() > 4 => {
                        let i = if kind == 2 {
                            5
                        } else {
                            4 + value % (assets.len() - 4)
                        };
                        let a = assets.swap_remove(i);
                        hidden.remove(&a.key);
                        tx.remove_assets(&[a.key])?;
                    }
                    7 => {
                        r.phase = if r.phase == TransferPhase::Copied {
                            TransferPhase::Copying
                        } else {
                            TransferPhase::Copied
                        };
                        tx.fixture_receipt(&r)?;
                    }
                    8 => {
                        for i in [1, 2] {
                            let a = &mut assets[i];
                            a.immich_stack = ImmichStackState::Stacked;
                            a.immich_stack_membership = Some(ImmichStackMembership {
                                id: format!("s{}", (value + i) % (1 + value % 2)),
                                primary_asset_id: "1".into(),
                                asset_count: 2,
                            });
                            put(tx, a)?;
                        }
                    }
                    9 | 10 => {
                        let k = &assets[index].key;
                        let on = hidden.insert(k.clone());
                        if !on {
                            hidden.remove(k);
                        }
                        tx.fixture_block(k, on, on)?;
                    }
                    _ => {
                        let a = &mut assets[index];
                        match kind {
                            11 => a.resources[0].name = format!("image-{}", value % 4),
                            12 => {
                                a.captured_at =
                                    Some(f64::from(u8::try_from(value % 3).unwrap_or_default()));
                            }
                            _ => a.resources[0].sha1 = Some(format!("{:040x}", value % 4)),
                        }
                        put(tx, a)?;
                    }
                }
                Ok(())
            })?;
            assert!(
                c.read(|tx| oracle(tx, &assets, &hidden, &r))?,
                "oracle mismatch seed={seed} event={step}"
            );
        }
    }
    Ok(())
}

#[test]
fn presence_depends_on_session_and_scope_inventory() {
    let mut assets = [
        asset(Provider::Apple, 0),
        asset(Provider::Immich, 1),
        asset(Provider::Amazon, 2),
        asset(Provider::Immich, 3),
    ];
    assets[3].key.scope = "other".into();
    for variant in 0..4 {
        for (i, a) in assets.iter_mut().enumerate() {
            a.resources[0].sha1 = if variant == 0 {
                None
            } else {
                Some(format!("{:040x}", if variant == 2 { i } else { 1 }))
            };
            a.is_offline = variant == 3 && i == 1;
        }
        for mask in 1..16u64 {
            let group = assets
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, a)| a.clone())
                .collect::<Vec<_>>();
            for state in 0..256u64 {
                let mut flags = ScopeFlags::default();
                let mut scopes = vec![];
                for (i, a) in assets.iter().enumerate() {
                    let mut s = snapshot(a.clone());
                    let bit = 1 << i;
                    flags.providers[s.provider as usize] |= bit;
                    match state >> (2 * i) & 3 {
                        0 => s.access = ScanAccess::Unavailable,
                        1 => s.scanned_at = None,
                        2 => s.access = ScanAccess::Limited,
                        _ => (),
                    }
                    if s.access != ScanAccess::Unavailable && s.scanned_at.is_some() {
                        flags.current |= bit;
                    }
                    if s.completely_indexed() {
                        flags.indexed |= bit;
                    }
                    scopes.push(s);
                }
                assert_eq!(
                    presence(materialize::class(&group, false), mask, &flags),
                    unify::group_presence(&group, &scopes)
                );
            }
        }
    }
}
#[test]
fn merge_split_and_regrant_never_restore_selection() -> Test {
    let a = asset(Provider::Apple, 0);
    let b = asset(Provider::Immich, 0);
    let c = CatalogFixture::new()
        .snapshot(snapshot(a.clone()))
        .build()?;
    let selected = || {
        c.read(|tx| {
            Ok(tx
                .db
                .query_row("SELECT count(*) FROM selection", [], |r| r.get::<_, i64>(0))?)
        })
    };
    let first = c.read(|tx| tx.asset_pk(&a.key))?;
    c.write(|tx| {
        tx.set_apple_gate(true)?;
        tx.select(first)
    })?;
    assert_eq!(selected()?, 1);
    c.write(|tx| put(tx, &b))?;
    assert_eq!(selected()?, 0);
    let second = c.read(|tx| tx.asset_pk(&b.key))?;
    c.write(|tx| tx.select(first))?;
    assert_eq!(selected()?, 0);
    for gate in [false, true] {
        c.write(|tx| {
            tx.select(first)?;
            tx.select(second)
        })?;
        assert_eq!(selected()?, 2);
        c.write(|tx| {
            if gate {
                tx.set_apple_gate(false)
            } else {
                tx.fixture_block(&a.key, false, true)
            }
        })?;
        assert_eq!(selected()?, 0);
        c.write(|tx| {
            if gate {
                tx.set_apple_gate(true)
            } else {
                tx.fixture_block(&a.key, false, false)
            }
        })?;
        assert_eq!(selected()?, 0);
    }
    c.write(|tx| tx.remove_assets(&[b.key]))?;
    assert_eq!(selected()?, 0);
    Ok(())
}
#[test]
fn old_epoch_resets_and_newer_catalog_survives() -> Test {
    let root = fixture::Temp::new()?;
    let path = root.0.join("catalog.sqlite3");
    let db = rusqlite::Connection::open(&path)?;
    db.execute_batch("CREATE TABLE legacy(id);")?;
    db.pragma_update(None, "user_version", CATALOG_EPOCH - 1)?;
    drop(db);
    let c = Catalog::open(&root.0)?;
    c.read(|tx| {
        assert!(tx.db.prepare("SELECT * FROM legacy").is_err());
        assert_eq!(
            tx.db
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
            CATALOG_EPOCH
        );
        Ok(())
    })?;
    drop(c);
    let db = rusqlite::Connection::open(&path)?;
    db.execute_batch("CREATE TABLE future(id);")?;
    db.pragma_update(None, "user_version", CATALOG_EPOCH + 1)?;
    drop(db);
    assert!(matches!(
        Catalog::open(&root.0),
        Err(StoreError::UnsupportedCatalogVersion)
    ));
    rusqlite::Connection::open(path)?.prepare("SELECT * FROM future")?;
    Ok(())
}

#[test]
fn wal_readers_keep_their_snapshot_across_commits() -> Test {
    let root = fixture::Temp::new()?;
    let c = Catalog::open(&root.0)?;
    assert!(std::sync::Arc::ptr_eq(&c, &Catalog::open(&root.0)?));
    let a = asset(Provider::Apple, 1);
    c.read(|first| {
        assert!(first.asset(&a.key)?.is_none());
        c.read(|second| {
            assert!(second.asset(&a.key)?.is_none());
            c.write(|tx| put(tx, &a)).map_err(|_| StoreError::Storage)?;
            assert!(first.asset(&a.key)?.is_none());
            assert!(second.asset(&a.key)?.is_none());
            c.read(|third| {
                assert_eq!(third.asset(&a.key)?, Some(a.clone()));
                Ok(())
            })
        })
    })?;
    let rejected = CommitError::Rejected(StoreError::Storage);
    let unknown = CommitError::Unknown(StoreError::Storage);
    c.fail_commit(1, rejected)?;
    assert_eq!(
        c.write(|tx| tx.remove_assets(std::slice::from_ref(&a.key)))
            .err(),
        Some(rejected)
    );
    assert_eq!(c.seq(), ChangeSeq(1));
    assert!(c.read(|tx| tx.asset(&a.key))?.is_some());
    c.fail_commit(1, unknown)?;
    assert_eq!(
        c.write(|tx| tx.remove_assets(std::slice::from_ref(&a.key)))
            .err(),
        Some(unknown)
    );
    assert!(c.read(|tx| tx.asset(&a.key))?.is_none());
    assert!(
        matches!(c.changes_since(ChangeSeq(0)),Changes::Since(ChangeSeq(2),v) if v[0].photos==v[1].photos && v[1].photos.len()==1)
    );
    Ok(())
}

#[test]
fn gated_counts_badges_and_text_exclude_apple_even_when_the_join_survives() -> Test {
    let mut a = asset(Provider::Apple, 1);
    a.is_favorite = true;
    a.name = "private".into();
    a.deletion_blockers.push("blocked".into());
    let b = asset(Provider::Immich, 1);
    let mut s = snapshot(a);
    s.access = ScanAccess::Unavailable;
    let c = CatalogFixture::new()
        .snapshot(s)
        .snapshot(snapshot(b))
        .build()?;
    c.read(|tx|{
 let fields=tx.db.query_row("SELECT member_count,ungated_members,flags,ungated_flags,ungated_text FROM photo JOIN photo_text ON id=photo_id",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,String>(4)?)))?;
 assert_eq!((fields.0,fields.1,fields.2,fields.3),(2,1,17,0));
 assert!(!fields.4.contains("private"));
 for gated in [0,1]{
 assert_eq!(tx.db.query_row("SELECT total,favorites FROM photo_stat WHERE gated=?",[gated],|r|Ok((r.get::<_,i32>(0)?,r.get::<_,i32>(1)?)))?,(1,1-gated));
 }
 Ok(())
 })?;
    Ok(())
}

#[test]
fn unchanged_apple_assets_still_change_the_gated_preview_layout() -> Test {
    let catalog = Catalog::open_temp()?;
    let scope = catalog
        .write(|tx| tx.scope(Provider::Apple, "Apple"))?
        .value;
    let items = [asset(Provider::Apple, 1), asset(Provider::Apple, 2)];
    let first = catalog.write(|tx| tx.begin_apple_full_scan(scope))?.value;
    catalog.write(|tx| tx.scan_batch(first, &items, &[]))?;
    catalog.write(|tx| {
        tx.finish_scan(
            first,
            &ScanEnd::Full {
                access: ScanAccess::Full,
                scanned_at: 1.,
                token: Some(ChangeToken(vec![1])),
            },
        )?;
        tx.set_apple_gate(false)
    })?;

    let start = catalog.write(|tx| tx.begin_apple_full_scan(scope))?;
    let mut since = start.seq;
    for (index, item) in items.iter().enumerate() {
        let page =
            catalog.write(|tx| tx.scan_batch(start.value, std::slice::from_ref(item), &[]))?;
        assert_eq!(page.value.changed, 0);
        catalog.read(|tx| {
            let b = tx.browse(crate::browse::Criteria::default())?;
            assert_eq!(b.whole_timeline(), index + 1 == items.len());
            let ids = tx
                .db
                .prepare("SELECT id FROM photo ORDER BY id")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()?;
            assert_eq!(ids.len(), 2);
            let tiles = b.tiles(&ids)?;
            assert_eq!(tiles.len(), index + 1);
            assert!(tiles.iter().any(|tile| tile.key == item.key));
            assert_eq!(usize::try_from(b.counts()?[0]).ok(), Some(index + 1));
            let mut seen = 0;
            b.visit(None, true, |_, _| {
                seen += 1;
                true
            })?;
            assert_eq!(seen, index + 1);
            Ok(())
        })?;
        assert!(
            matches!(catalog.changes_since(since), Changes::Since(_, changes)
            if changes.iter().any(|c| c.layout || c.scopes_changed))
        );
        since = page.seq;
    }
    // A replacement scan also removes the prior scan's provisional rows.
    catalog.write(|tx| tx.begin_apple_full_scan(scope))?;
    assert!(
        matches!(catalog.changes_since(since), Changes::Since(_, changes)
        if changes.iter().any(|c| c.layout || c.scopes_changed))
    );
    Ok(())
}

#[test]
fn scan_sweeps_are_bounded_and_only_the_last_batch_advances_the_token() -> Test {
    let c = Catalog::open_temp()?;
    let items = (0..515)
        .map(|i| asset(Provider::Apple, i))
        .collect::<Vec<_>>();
    let scope = c.write(|tx| tx.scope(Provider::Apple, "Apple"))?.value;
    let start = || c.write(|tx| tx.begin_scan(scope)).map(|v| v.value);
    let stale = start()?;
    let scan = start()?;
    assert!(matches!(
        c.write(|tx| tx.scan_batch(stale, &[], &[])),
        Err(CommitError::Rejected(StoreError::Stale))
    ));
    for batch in items.chunks(512) {
        c.write(|tx| tx.scan_batch(scan, batch, &[]))?;
    }
    let end = |v| ScanEnd::Full {
        access: ScanAccess::Full,
        scanned_at: 1.,
        token: Some(ChangeToken(vec![v])),
    };
    let token = || {
        c.read(|tx| {
            Ok(tx.db.query_row("SELECT change_token FROM scope", [], |r| {
                r.get::<_, Vec<u8>>(0)
            })?)
        })
    };
    c.write(|tx| tx.finish_scan(scan, &end(1)))?;
    let scan = start()?;
    let result = c.write(|tx| tx.scan_batch(scan, &items[..1], &[]))?;
    assert_eq!(result.value.changed, 0);
    let first = c.write(|tx| tx.finish_scan(scan, &end(2)))?.value;
    assert_eq!((first.removed, first.finished), (512, false));
    assert_eq!(token()?, [1]);
    let last = c.write(|tx| tx.finish_scan(scan, &end(2)))?.value;
    assert_eq!((last.removed, last.finished), (2, true));
    assert_eq!(token()?, [2]);
    assert_eq!(c.largest_closure(), 512);
    let delta = start()?;
    c.write(|tx| tx.scan_batch(delta, &items[1..3], &["0".into()]))?;
    c.write(|tx| {
        tx.finish_scan(
            delta,
            &ScanEnd::Delta {
                token: ChangeToken(vec![3]),
            },
        )
    })?;
    assert_eq!(token()?, [3]);
    assert!(c.read(|tx| tx.asset(&items[0].key))?.is_none());
    assert!(c.read(|tx| tx.asset(&items[1].key))?.is_some());
    Ok(())
}

#[test]
fn only_apple_scan_membership_is_visible_to_readers() -> Test {
    let catalog = Catalog::open_temp()?;
    for provider in [Provider::Immich, Provider::Amazon, Provider::Apple] {
        let a = asset(provider, 1);
        let scope = catalog.write(|tx| tx.scope(provider, &a.key.scope))?.value;
        let scan = catalog.write(|tx| tx.begin_scan(scope))?.value;
        catalog.write(|tx| tx.scan_batch(scan, std::slice::from_ref(&a), &[]))?;
        assert!(catalog.write(|tx| tx.scan_seen(scan, "1"))?.value);
        let public = catalog.read(|tx| {
            Ok(tx
                .db
                .query_row("SELECT EXISTS(SELECT 1 FROM scan_seen)", [], |row| {
                    row.get::<_, bool>(0)
                })?)
        })?;
        assert_eq!(public, provider == Provider::Apple);
        let stats = |open| -> Test {
            let scopes = catalog.read(|tx| tx.scope_rows(open))?;
            let row = scopes
                .iter()
                .find(|s| s.provider == provider)
                .ok_or("missing scope")?;
            let visible = open || provider != Provider::Apple;
            let witnessed = catalog.read(|tx| tx.visible_id(&a.key, open))?.is_some();
            assert_eq!(row.count, u32::from(witnessed));
            assert_eq!(row.pending, row.count);
            if visible {
                assert_eq!(row.count, 1);
            }
            Ok(())
        };
        stats(false)?;
        stats(true)?;
        catalog.write(|tx| tx.cancel_scan(scan))?;
        stats(false)?;
        stats(true)?;
        let next = catalog.write(|tx| tx.begin_scan(scope))?.value;
        assert!(!catalog.write(|tx| tx.scan_seen(next, "1"))?.value);
        catalog.write(|tx| {
            tx.finish_scan(
                next,
                &ScanEnd::Full {
                    access: ScanAccess::Full,
                    scanned_at: 1.,
                    token: None,
                },
            )
        })?;
        assert!(catalog.read(|tx| tx.asset(&a.key))?.is_none());
    }
    Ok(())
}

#[test]
fn unchanged_full_scan_commits_no_photo_changes() -> Test {
    for provider in [Provider::Apple, Provider::Immich] {
        let c = Catalog::open_temp()?;
        let assets = [asset(provider, 1), asset(provider, 2)];
        let scope = c
            .write(|tx| tx.scope(provider, &assets[0].key.scope))?
            .value;
        let scan = |at| -> Test {
            let id = c.write(|tx| tx.begin_scan(scope))?.value;
            for a in &assets {
                let batch = c.write(|tx| tx.scan_batch(id, std::slice::from_ref(a), &[]))?;
                if at == 2 {
                    assert_eq!(batch.value.changed, 0);
                }
            }
            let end = ScanEnd::Full {
                access: ScanAccess::Full,
                scanned_at: f64::from(at),
                token: None,
            };
            let result = c.write(|tx| tx.finish_scan(id, &end))?;
            assert!(result.value.finished);
            assert_eq!(result.value.removed, 0);
            Ok(())
        };
        scan(1)?;
        if provider == Provider::Immich {
            let key = &assets[0].key;
            let pk = c.read(|tx| tx.asset_pk(key))?;
            c.write(|tx| {
                tx.set_fences(
                    "visibility",
                    fences::FenceKind::ImmichVisibility,
                    std::slice::from_ref(key),
                )?;
                tx.grant_presentation(pk, true)
            })?;
        }
        c.write(|tx| {
            for op in ["INSERT", "UPDATE", "DELETE"] {
                tx.db.execute_batch(&format!(
                    "CREATE TEMP TRIGGER unchanged_{op} BEFORE {op} ON photo
                     BEGIN SELECT RAISE(ABORT, 'unexpected photo change'); END;"
                ))?;
            }
            Ok(())
        })?;
        let before = c.seq();
        scan(2)?;
        let Changes::Since(_, changes) = c.changes_since(before) else {
            return Err(StoreError::Invalid.into());
        };
        assert!(
            changes
                .iter()
                .all(|change| change.photos.is_empty() && !change.overflow && !change.layout)
        );
        c.read(|tx| {
            assert!(tx.matches_rebuild()?);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn scan_preserves_verified_originals_and_fences_duplicate_apple_keys() -> Test {
    let c = Catalog::open_temp()?;
    let mut a = asset(Provider::Apple, 1);
    let scope = c.write(|tx| tx.scope(Provider::Apple, "Apple"))?.value;
    let original = a.clone();
    a.resources[0].sha1 = Some("a".repeat(40));
    c.write(|tx| put(tx, &a))?;
    let scan = c.write(|tx| tx.begin_scan(scope))?.value;
    c.write(|tx| tx.scan_batch(scan, std::slice::from_ref(&original), &[]))?;
    assert_eq!(c.read(|tx| tx.asset(&a.key))?, Some(a.clone()));
    assert_eq!(c.read(|tx| tx.scope_flags(1, 1))?.indexed, 0);
    c.write(|tx| tx.scan_batch(scan, &[original], &[]))?;
    assert_eq!(
        c.read(|tx| Ok(tx
            .db
            .query_row("SELECT count(*) FROM photo", [], |r| r.get::<_, i64>(0))?))?,
        0
    );
    let scan = c.write(|tx| tx.begin_scan(scope))?.value;
    c.write(|tx| tx.scan_batch(scan, &[a], &[]))?;
    c.write(|tx| {
        tx.finish_scan(
            scan,
            &ScanEnd::Full {
                access: ScanAccess::Full,
                scanned_at: 1.,
                token: None,
            },
        )
    })?;
    assert_eq!(c.read(|tx| tx.scope_flags(1, 1))?.indexed, 1);
    assert_eq!(
        c.read(|tx| Ok(tx
            .db
            .query_row("SELECT count(*) FROM photo", [], |r| r.get::<_, i64>(0))?))?,
        1
    );
    Ok(())
}

#[test]
fn distinct_instant_bits_remain_distinct_across_a_rebuild() -> Test {
    let mut a = asset(Provider::Apple, 1);
    a.captured_at = Some(-0.0);
    let mut b = asset(Provider::Immich, 1);
    b.captured_at = Some(0.0);
    let c = CatalogFixture::new()
        .snapshot(snapshot(a))
        .snapshot(snapshot(b))
        .build()?;
    c.read(|tx| {
        assert!(tx.matches_rebuild()?);
        assert_eq!(
            tx.db
                .query_row("SELECT count(*) FROM photo", [], |r| r.get::<_, i64>(0))?,
            2
        );
        Ok(())
    })?;
    Ok(())
}

#[test]
fn analysis_jobs_and_revisions_rollback_together() -> Test {
    let c = Catalog::open_temp()?;
    let mut a = asset(Provider::Immich, 1);
    let scope=c.write(|tx|{
 tx.db.execute_batch("INSERT INTO models VALUES('m','{}',NULL,1); INSERT INTO generations VALUES(1,'m','{}',1,'ready',NULL);")?;
 let scope=tx.scope(a.key.provider,&a.key.scope)?;
 let scan=tx.begin_scan(scope)?;
 tx.scan_batch(scan,std::slice::from_ref(&a),&[])?;
 tx.finish_scan(scan,&ScanEnd::Full{access:ScanAccess::Full,scanned_at:1.,token:None})?;
 Ok(scope)
 })?.value;
    a.revision = "2".into();
    c.fail_commit(1, CommitError::Rejected(StoreError::Storage))?;
    assert!(
        c.write(|tx| tx.upsert_assets(scope, std::slice::from_ref(&a), Upsert::Verified))
            .is_err()
    );
    c.read(|tx| {
        assert_eq!(tx.asset(&a.key)?.ok_or(StoreError::Invalid)?.revision, "1");
        assert_eq!(
            tx.db
                .query_row("SELECT count(*) FROM jobs", [], |r| r.get::<_, i64>(0))?,
            1
        );
        Ok(())
    })?;
    c.write(|tx| tx.upsert_assets(scope, std::slice::from_ref(&a), Upsert::Verified))?;
    c.read(|tx| {
        assert_eq!(
            tx.db
                .query_row("SELECT state FROM jobs ORDER BY id LIMIT 1", [], |r| r
                    .get::<_, String>(
                    0
                ))?,
            "obsolete"
        );
        assert_eq!(
            tx.db.query_row(
                "SELECT state FROM jobs WHERE revision=(SELECT analysis_revision FROM asset)",
                [],
                |r| r.get::<_, String>(0)
            )?,
            "awaiting"
        );
        assert_eq!(
            tx.db.query_row("SELECT state FROM generations", [], |r| r
                .get::<_, String>(0))?,
            "building"
        );
        Ok(())
    })?;
    Ok(())
}
#[test]
fn opening_forgets_preview_and_selection_but_keeps_albums_trash_and_settings() -> Test {
    let root = fixture::Temp::new()?;
    let c = Catalog::open(&root.0)?;
    let mut a = asset(Provider::Apple, 1);
    a.resources[0].sha1 = Some("a".repeat(40));
    let mut b = asset(Provider::Immich, 2);
    b.resources[0].sha1 = Some("a".repeat(40));
    b.captured_at = Some(9.);
    let (scope, album) = c
        .write(|tx| {
            tx.set_apple_gate(true)?;
            put(tx, &a)?;
            put(tx, &b)?;
            let scope = tx.scope(a.key.provider, &a.key.scope)?;
            tx.put_album_scope(scope, ScanAccess::Full, &vec!["collection"])?;
            let album = tx.put_album(scope, "album", 0, "title", &"body")?;
            tx.put_members(album, 0, &["one".into(), "two".into()])?;
            tx.put_trash(scope, "item", 0, &"trashed")?;
            tx.put_kv("setting", &true, None)?;
            Ok((scope, album))
        })?
        .value;
    c.write(|tx| {
        let pk = tx.read().asset_pk(&b.key)?;
        tx.prefer_preview(pk)?;
        tx.grant_presentation(pk, true)?;
        tx.select(pk)?;
        tx.select(tx.read().asset_pk(&a.key)?)?;
        Ok(())
    })?;
    c.read(|tx| {
        assert!(
            tx.db
                .query_row("SELECT sort_instant=9 FROM photo", [], |r| r
                    .get::<_, bool>(0))?
        );
        assert_eq!(
            tx.db
                .query_row("SELECT count(*) FROM selection", [], |r| r.get::<_, i64>(0))?,
            2
        );
        Ok(())
    })?;
    drop(c);
    let c = Catalog::open(&root.0)?;
    c.read(|tx|{
 assert!(tx.db.query_row("SELECT sort_instant=1 AND NOT EXISTS(SELECT 1 FROM selection) AND NOT EXISTS(SELECT 1 FROM preview_preference) AND NOT EXISTS(SELECT 1 FROM presentation_grant) FROM photo",[],|r|r.get::<_,bool>(0))?);
 assert_eq!(tx.album::<String>(scope,"album")?,"body");
 assert_eq!(tx.members(album,0)?,["one","two"]);
 assert_eq!(tx.trash_page::<String>(scope,0)?,["trashed"]);
 assert!(tx.kv::<bool>("setting")?.ok_or(StoreError::Invalid)?.value);
 Ok(())
 })?;
    assert_eq!(
        c.write(|tx| tx.put_kv("setting", &false, None)).err(),
        Some(CommitError::Rejected(StoreError::Stale))
    );
    Ok(())
}

#[test]
fn duplicate_groups_follow_separate_writes_and_fingerprint_changes() -> Test {
    let mut a = asset(Provider::Immich, 1);
    let mut b = asset(Provider::Immich, 2);
    a.resources[0].sha1 = Some("ab".repeat(20));
    b.resources[0].sha1.clone_from(&a.resources[0].sha1);
    let c = CatalogFixture::new()
        .snapshot(snapshot(a.clone()))
        .build()?;
    let groups = || c.read(|tx| tx.duplicates(u64::MAX, true, &[], 10));
    assert_eq!(groups()?, []);
    c.write(|tx| put(tx, &b))?;
    let signature = assets::signature(&a).ok_or(StoreError::Invalid)?;
    assert_eq!(
        groups()?,
        [organization::DuplicateGroup {
            signature: signature.clone(),
            copies: 2,
            cover: Some(1)
        }]
    );
    c.read(|tx| {
        assert_eq!(tx.duplicates(u64::MAX, true, &signature, 10)?, []);
        assert_eq!(
            tx.records(
                u64::MAX,
                true,
                &organization::Group::Duplicate(signature),
                0,
                10
            )?
            .len(),
            2
        );
        Ok(())
    })?;
    b.resources[0].bytes = Some(13);
    c.write(|tx| put(tx, &b))?;
    assert_eq!(groups()?, []);
    b.resources[0].bytes = Some(12);
    c.write(|tx| put(tx, &b))?;
    assert_eq!(groups()?.len(), 1);
    c.write(|tx| tx.remove_assets(&[a.key]))?;
    assert_eq!(groups()?, []);
    Ok(())
}

#[test]
fn retained_analysis_jobs_never_attach_to_a_replacement_asset() -> Test {
    let a = asset(Provider::Immich, 1);
    let b = asset(Provider::Immich, 2);
    let c = CatalogFixture::new()
        .snapshot(snapshot(a.clone()))
        .build()?;
    c.write(|tx| {
        tx.db.execute_batch(
            "INSERT INTO models VALUES('m','{}',NULL,1);
            INSERT INTO generations VALUES(1,'m','{}',1,'ready',NULL);
            INSERT INTO shards VALUES(1,1,'ready');
            INSERT INTO jobs SELECT 1,1,scope_id,analysis_id,analysis_revision,'done',1,NULL FROM asset;",
        )?;
        tx.remove_assets(&[a.key])?;
        put(tx, &b)?;
        let stale = tx
            .db
            .query_row("SELECT state FROM jobs WHERE id=1", [], |r| {
                r.get::<_, String>(0)
            })?;
        assert_eq!(stale, "obsolete");
        let attached: i64 = tx.db.query_row(
            "SELECT count(*) FROM jobs WHERE asset=(SELECT analysis_id FROM asset)",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(attached, 1);
        Ok(())
    })?;
    let pending = c.read(|tx| tx.pending_embeddings("m", 2))?;
    let [(_, _, waiting)] = pending.as_slice() else {
        return Err("one asset waits for its analysis".into());
    };
    assert_eq!(waiting.key, b.key);
    Ok(())
}

#[test]
fn timeline_anchors_match_ordered_iteration_across_undated_boundary() -> Test {
    use crate::browse::Criteria;
    let c = Catalog::open_temp()?;
    for dated in [0u16, 1, 4095, 4096, 4097, 8192, 12300] {
        c.write(|tx| {
            tx.db.execute("DELETE FROM photo", [])?;
            tx.db.execute("WITH RECURSIVE t(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM t WHERE n<12300)
                INSERT INTO photo SELECT n,1,0,1,0,n,CASE WHEN n<=? THEN n%3 END,NULL,'',0,0,0,NULL,NULL FROM t",[dated])?;
            tx.db.execute("UPDATE photo_stat SET total=12300 WHERE gated=0",[])?;
            Ok(())
        })?;
        c.read(|tx| {
            for descending in [true, false] {
                let b = tx.browse(Criteria {
                    apple_ok: true,
                    descending,
                    ..Criteria::default()
                })?;
                let (count, anchors) = b.timeline_anchors()?;
                let mut all = vec![];
                b.visit(None, true, |_, s| {
                    all.push((s.id, s.instant));
                    true
                })?;
                assert_eq!(count as usize, all.len());
                for (offset, anchor) in anchors.iter().enumerate() {
                    for skip in [0u32, 1, 3840, 4095] {
                        let start = offset * 4096 + skip as usize;
                        let page = b.dated_page(anchor, skip, 256)?;
                        if start + 256 <= usize::from(dated) {
                            let ids = page
                                .ok_or(StoreError::Invalid)?
                                .into_iter()
                                .map(|s| (s.id, s.instant))
                                .collect::<Vec<_>>();
                            assert_eq!(ids, all[start..start + 256]);
                        } else {
                            assert!(page.is_none());
                        }
                    }
                }
                assert_eq!(
                    anchors
                        .into_iter()
                        .map(|s| (s.id, s.instant))
                        .collect::<Vec<_>>(),
                    all.into_iter().step_by(4096).collect::<Vec<_>>()
                );
            }
            for criteria in [
                Criteria::default(),
                Criteria {
                    apple_ok: true,
                    require: 1,
                    ..Criteria::default()
                },
                Criteria {
                    apple_ok: true,
                    divisor: 1,
                    ..Criteria::default()
                },
                Criteria {
                    apple_ok: true,
                    order: crate::browse::Order::Name,
                    ..Criteria::default()
                },
            ] {
                assert!(!tx.browse(criteria)?.whole_timeline());
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn fresh_scan_shortcut_is_snapshot_local_and_never_includes_out_of_band_rows() -> Test {
    let c = Catalog::open_temp()?;
    let scan = c
        .write(|tx| {
            let scope = tx.scope(Provider::Apple, "Apple")?;
            tx.begin_apple_full_scan(scope)
        })?
        .value;
    let items = [asset(Provider::Apple, 1), asset(Provider::Apple, 2)];
    c.write(|tx| tx.scan_batch(scan, &items[..1], &[]))?;
    let visible = |tx: &ReadTx<'_>, fresh, expected| -> Result<()> {
        assert_eq!(tx.fresh_apple_scan, fresh);
        let b = tx.browse(browse::Criteria::default())?;
        assert_eq!(b.whole_timeline(), fresh);
        let mut ids = Vec::new();
        b.visit(None, false, |_, cursor| {
            ids.push(cursor.id);
            true
        })?;
        assert_eq!(ids.len(), expected);
        assert_eq!(b.tiles(&ids)?.len(), expected);
        Ok(())
    };
    c.snapshot(|tx, _| {
        visible(tx, true, 1)?;
        c.write(|w| put(w, &items[1]))
            .map_err(|_| StoreError::Storage)?;
        // The first read stays pinned while the following read loses the shortcut.
        visible(tx, true, 1)
    })?;
    c.snapshot(|tx, _| visible(tx, false, 1))?;
    c.write(|tx| {
        tx.hide_apple_preview()?;
        Ok(())
    })?;
    c.snapshot(|tx, _| visible(tx, false, 0))?;
    Ok(())
}

#[test]
fn favorite_cache_is_scoped_to_open_snapshots_and_expires_on_other_writes() -> Test {
    let c = Catalog::open_temp()?;
    let mut a = asset(Provider::Apple, 1);
    c.write(|tx| put(tx, &a))?;
    let first = c.snapshot(|tx, _| {
        assert_eq!(tx.scope_rows(true)?[0].count, 1);
        tx.open_scopes.clone().ok_or(StoreError::Invalid)
    })?;
    a.is_favorite = true;
    c.store_verified(std::slice::from_ref(&a))?;
    c.snapshot(|tx, _| {
        let cache = tx.open_scopes.as_ref().ok_or(StoreError::Invalid)?;
        assert!(std::sync::Arc::ptr_eq(cache, &first));
        assert_eq!(tx.scope_rows(false)?[0].count, 0);
        assert_eq!(tx.asset(&a.key)?.as_ref(), Some(&a));
        Ok(())
    })?;
    a.revision.push('x');
    c.store_verified(std::slice::from_ref(&a))?;
    c.snapshot(|tx, _| {
        let cache = tx.open_scopes.as_ref().ok_or(StoreError::Invalid)?;
        assert!(!std::sync::Arc::ptr_eq(cache, &first));
        assert_eq!(tx.asset(&a.key)?.as_ref(), Some(&a));
        Ok(())
    })?;
    Ok(())
}

#[test]
fn raw_jpeg_badge_uses_only_visible_originals() -> Test {
    fn badge(
        items: Vec<LibrarySnapshot>,
        apple_ok: bool,
    ) -> std::result::Result<u8, Box<dyn std::error::Error>> {
        let mut fixture = CatalogFixture::new();
        for s in items {
            fixture = fixture.snapshot(s);
        }
        let catalog = fixture.build()?;
        Ok(catalog.read(|tx| {
            let b = tx.browse(crate::browse::Criteria {
                apple_ok,
                ..Default::default()
            })?;
            let id = tx
                .db
                .query_row("SELECT id FROM photo", [], |row| row.get(0))?;
            let tiles = b.tiles(&[id])?;
            assert_eq!(tiles.len(), 1);
            Ok(tiles[0].badges)
        })?)
    }
    let mut raw = asset(Provider::Apple, 1);
    raw.resources[0].role = ResourceRole::RawImage;
    raw.resources[0].name = "IMG.RW2".into();
    assert_eq!(badge(vec![snapshot(raw.clone())], true)?, 8);
    let mut image = asset(Provider::Immich, 2);
    image.resources[0].name = "IMG.JpEg".into();
    assert_eq!(badge(vec![snapshot(image.clone())], true)?, 0);
    let mut pair = raw.clone();
    let mut companion = image.resources[0].clone();
    companion.id = "jpeg".into();
    pair.resources.push(companion);
    assert_eq!(badge(vec![snapshot(pair.clone())], true)?, 8 | 32);
    pair.resources[1].role = ResourceRole::Auxiliary;
    assert_eq!(badge(vec![snapshot(pair.clone())], true)?, 8);
    pair.resources[1].role = ResourceRole::Image;
    pair.resources[1].name = "IMG.HEIC".into();
    assert_eq!(badge(vec![snapshot(pair)], true)?, 8);

    let mut remote = asset(Provider::Immich, 1);
    remote.resources = raw.resources.clone();
    raw.resources[0].name = "IMG.jpg".into();
    raw.resources[0].role = ResourceRole::Image;
    let mut apple = snapshot(raw);
    apple.assets[0].resources.push(PhotoResource {
        id: "raw".into(),
        ..remote.resources[0].clone()
    });
    for allowed in [false, true] {
        assert_eq!(
            badge(vec![apple.clone(), snapshot(remote.clone())], allowed)?,
            if allowed { 8 | 32 } else { 8 }
        );
    }

    for item in [&mut remote, &mut image] {
        item.immich_stack = ImmichStackState::Stacked;
        item.immich_stack_membership = Some(ImmichStackMembership {
            id: "stack".into(),
            primary_asset_id: "2".into(),
            asset_count: 2,
        });
    }
    let mut stack = snapshot(remote);
    stack.assets.push(image);
    assert_eq!(badge(vec![stack], true)?, 8 | 32);
    Ok(())
}

#[path = "past.rs"]
mod past;

#[test]
fn album_refresh_retains_unchanged_members_but_replaces_order_and_removals() -> Test {
    let root = fixture::Temp::new()?;
    let c = Catalog::open(&root.0)?;
    let keys = (0..520)
        .map(|i| asset(Provider::Apple, i).key)
        .collect::<Vec<_>>();
    c.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        let old = [
            ("one", "old", &false, keys.as_slice()),
            ("two", "next", &true, &keys[..2]),
        ];
        tx.refresh_albums(scope, ScanAccess::Full, &vec!["first"], old.into_iter())?;
        let id: i64 = tx
            .db
            .query_row("SELECT id FROM album WHERE native_id='one'", [], |r| {
                r.get(0)
            })?;
        // Renaming, reordering albums and changing permissions must not
        // rewrite an unchanged list, even beyond the first page.
        tx.db.execute_batch(
            "CREATE TEMP TRIGGER reject_member_delete BEFORE DELETE ON album_member
           WHEN OLD.album_id=(SELECT id FROM album WHERE native_id='one')
           BEGIN SELECT RAISE(ABORT,'unexpected deletion'); END;
           CREATE TEMP TRIGGER reject_member_insert BEFORE INSERT ON album_member
           WHEN NEW.album_id=(SELECT id FROM album WHERE native_id='one')
           BEGIN SELECT RAISE(ABORT,'unexpected insertion'); END;",
        )?;
        let changed = [
            ("three", "empty", &true, &keys[..0]),
            ("one", "renamed", &true, keys.as_slice()),
        ];
        tx.refresh_albums(
            scope,
            ScanAccess::Limited,
            &vec!["second"],
            changed.into_iter(),
        )?;
        assert!(tx.read().album::<bool>(scope, "one")?);
        assert_eq!(
            tx.read().album_scope::<Vec<String>>(scope)?.0,
            ScanAccess::Limited
        );
        assert_eq!(tx.read().members(id, 512)?.len(), 8);
        assert!(tx.read().album::<bool>(scope, "two").is_err());
        tx.db.execute_batch(
            "DROP TRIGGER reject_member_delete; DROP TRIGGER reject_member_insert;",
        )?;
        let mut reordered = keys.clone();
        reordered.swap(517, 518);
        for list in [reordered.as_slice(), &keys[..2], &keys[..0], &keys[..4]] {
            tx.refresh_albums(
                scope,
                ScanAccess::Full,
                &(),
                [("one", "title", &true, list)].into_iter(),
            )?;
            let start = if list.len() > 512 { 512 } else { 0 };
            assert_eq!(
                tx.read()
                    .members(id, i64::try_from(start).map_err(|_| StoreError::Invalid)?)?,
                list.iter()
                    .skip(start)
                    .map(|k| k.asset_id.clone())
                    .collect::<Vec<_>>()
            );
        }
        tx.refresh_albums(
            scope,
            ScanAccess::Full,
            &(),
            std::iter::empty::<(&str, &str, &bool, &[AssetKey])>(),
        )?;
        assert_eq!(tx.read().members(id, 0)?, Vec::<String>::new());
        Ok(())
    })?;
    Ok(())
}

/// 08:30 on 1 June in Tokyo, while it is still 31 May in UTC.
const EARLY_JUNE: f64 = 1_780_270_200.;

fn days(c: &Catalog) -> Result<BTreeSet<Option<i64>>> {
    c.read(|tx| {
        Ok(tx
            .db
            .prepare("SELECT local_day FROM photo")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    })
}

fn is_consistent(c: &Catalog) -> Result<bool> {
    c.read(|tx| Ok(tx.integrity_check()? && tx.matches_rebuild()?))
}

fn library_of_one_morning(count: usize) -> std::result::Result<Arc<Catalog>, CommitError> {
    let c = Catalog::open_temp()?;
    c.write(|tx| {
        for id in 0..count {
            let mut photo = asset(Provider::Immich, id);
            photo.captured_at = Some(EARLY_JUNE);
            put(tx, &photo)?;
        }
        Ok(())
    })?;
    Ok(c)
}

#[test]
fn days_begin_at_midnight_where_the_device_is() -> Test {
    let c = library_of_one_morning(1)?;
    assert_eq!(days(&c)?, BTreeSet::from([Some(20_260_531)]));
    c.set_timeline_zone("Asia/Tokyo")?;
    assert_eq!(days(&c)?, BTreeSet::from([Some(20_260_601)]));
    assert!(is_consistent(&c)?);

    let dated = c.seq();
    c.set_timeline_zone("Asia/Tokyo")?;
    assert_eq!(c.seq(), dated);
    c.set_timeline_zone("Mars/Olympus")?;
    assert_eq!(c.seq(), dated);
    Ok(())
}

#[test]
fn one_commit_dates_the_whole_library() -> Test {
    let c = library_of_one_morning(600)?;
    let before = c.seq();
    c.fail_commit(1, CommitError::Rejected(StoreError::Storage))?;
    assert!(c.set_timeline_zone("Asia/Tokyo").is_err());
    assert_eq!(days(&c)?, BTreeSet::from([Some(20_260_531)]));

    c.set_timeline_zone("Asia/Tokyo")?;
    assert_eq!(c.seq().0, before.0 + 1);
    assert_eq!(days(&c)?, BTreeSet::from([Some(20_260_601)]));
    assert!(is_consistent(&c)?);
    Ok(())
}
