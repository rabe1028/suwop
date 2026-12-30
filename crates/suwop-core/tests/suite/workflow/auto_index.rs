use super::*;

fn tick(network: bool) -> Event {
    Event::AutoIndex { network, now: 100. }
}

fn answer(
    core: &TestCore,
    effects: &mut [Effect],
    visited: usize,
    assets: &[StoredAsset],
) -> Result<(), String> {
    let [Effect::Io(request)] = effects else {
        return Err("expected one batch".into());
    };
    assert!(matches!(
        request.operation,
        ShellOperation::AppleFingerprint { .. }
    ));
    let next = core
        .resolve(
            request,
            ShellResponse {
                value: Some(json!({"visited": visited, "assets": assets})),
                error: None,
            },
        )
        .map_err(|e| e.to_string())?;
    assert!(next.is_empty());
    Ok(())
}

fn keys(effects: &[Effect], network: bool) -> Result<&[AssetKey], String> {
    let [Effect::Io(request)] = effects else {
        return Err("expected one request".into());
    };
    let ShellOperation::AppleFingerprint {
        keys,
        network: allowed,
        ..
    } = &request.operation
    else {
        return Err("index must not export files".into());
    };
    assert_eq!(network, *allowed);
    Ok(keys)
}

#[test]
fn auto_index_resumes_past_cloud_only_after_restart_and_retries_with_consent() -> Result<(), String>
{
    let shell = Shell::new();
    let model = index_failure_model(&shell);
    let listing = model.state.snapshots[0].clone();
    let core = TestCore::catalog_only(model);
    let mut page = core.process_event(tick(false));
    let requested = keys(&page, false)?.to_vec();
    assert_eq!(requested.len(), 2);
    assert!(!core.view().busy);
    answer(&core, &mut page, 1, &[])?;
    let mut fresh = TestLibrary::with_catalog(core.catalog.clone());
    fresh.ready = true;
    fresh.access.grant(&listing);
    drop(core);
    let core = TestCore::resume(TestApp, fresh);
    let mut rest = core.process_event(tick(false));
    assert_eq!(keys(&rest, false)?, &requested[1..]);
    let mut local = shell.source.assets[0].clone();
    local.key = requested[1].clone();
    local.is_favorite = true;
    answer(&core, &mut rest, 1, &[local])?;
    let saved = core.asset(&requested[1])?;
    assert!(saved.fingerprints_complete());
    assert!(!saved.is_favorite);
    assert!(core.process_event(tick(false)).is_empty());
    let cloud = core.process_event(tick(true));
    assert_eq!(keys(&cloud, true)?, &requested[..1]);
    Ok(())
}

#[test]
fn auto_index_discards_racing_and_cancelled_reads_and_retries_atomic_rollback() -> Result<(), String>
{
    let shell = Shell::new();
    let core = TestCore::catalog_only(index_failure_model(&shell));
    let mut page = core.process_event(tick(false));
    let [Effect::Io(request)] = page.as_mut_slice() else {
        return Err("missing fingerprint".into());
    };
    core.resolve(
        request,
        ShellResponse {
            value: None,
            error: Some(ShellFailure::Cancelled),
        },
    )
    .map_err(|e| e.to_string())?;
    for race in [true, false] {
        let mut page = core.process_event(tick(false));
        assert_eq!(keys(&page, false)?.len(), 2);
        if race {
            core.catalog
                .write(|tx| tx.put_kv("test", &1, None))
                .map_err(|e| format!("{e:?}"))?;
        } else {
            core.reject_next_commit()?;
        }
        answer(&core, &mut page, 2, &shell.source.assets)?;
        assert!(
            !core
                .asset(&shell.source.assets[0].key)?
                .fingerprints_complete()
        );
    }
    let mut page = core.process_event(tick(false));
    answer(&core, &mut page, 2, &shell.source.assets)?;
    assert!(
        core.asset(&shell.source.assets[0].key)?
            .fingerprints_complete()
    );
    Ok(())
}

#[test]
fn auto_index_requires_complete_unchanged_pair_and_full_grant() -> Result<(), String> {
    let mut shell = Shell::new();
    let asset = &mut shell.source.assets[0];
    asset.resources.push(PhotoResource {
        id: "1".into(),
        role: ResourceRole::RawImage,
        name: "test.dng".into(),
        bytes: Some(57),
        sha1: Some("b".repeat(40)),
    });
    let mut restricted = index_failure_model(&shell);
    restricted.state.snapshots[0].access = ScanAccess::Limited;
    assert!(
        TestCore::catalog_only(restricted)
            .process_event(tick(false))
            .is_empty()
    );
    for fault in ["missing", "renamed", "revision", "ok"] {
        let mut model = index_failure_model(&shell);
        for original in &mut model.state.snapshots[0].assets {
            original.resources[1].sha1 = None;
        }
        let core = TestCore::catalog_only(model);
        let mut page = core.process_event(tick(false));
        let mut returned = shell.source.assets[0].clone();
        match fault {
            "missing" => returned.resources[1].sha1 = None,
            "renamed" => returned.resources[1].name = "other.dng".into(),
            "revision" => returned.revision = "other".into(),
            _ => {}
        }
        answer(&core, &mut page, 2, &[returned])?;
        let stored = core.asset(&shell.source.assets[0].key)?;
        assert_eq!(stored.fingerprints_complete(), fault == "ok");
        assert_eq!(stored.resources[0].sha1.is_some(), fault == "ok");
    }
    Ok(())
}

#[test]
fn auto_index_prioritizes_new_and_changed_assets_without_replaying_cloud_prefix()
-> Result<(), String> {
    let mut shell = Shell::new();
    let model = index_failure_model(&shell);
    let mut listing = model.state.snapshots[0].assets.clone();
    let core = TestCore::catalog_only(model);
    let mut first = core.process_event(tick(false));
    let order = keys(&first, false)?.to_vec();
    answer(&core, &mut first, 1, &[])?;
    listing
        .iter_mut()
        .find(|a| a.key == order[0])
        .ok_or("missing edited asset")?
        .revision = "edited".into();
    let mut new = listing[0].clone();
    new.key.asset_id = "new".into();
    listing.push(new.clone());
    shell.source.assets = listing;
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 105.,
            time_zone: None,
        },
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    let mut newest = core.process_event(tick(false));
    assert_eq!(keys(&newest, false)?, &[new.key]);
    answer(&core, &mut newest, 1, &[])?;
    for expected in order {
        let mut page = core.process_event(tick(false));
        assert_eq!(keys(&page, false)?, &[expected]);
        answer(&core, &mut page, 1, &[])?;
    }
    assert!(core.process_event(tick(false)).is_empty());
    let retry = core.process_event(Event::AutoIndex {
        network: false,
        now: 90_000.,
    });
    assert_eq!(keys(&retry, false)?.len(), 3);
    Ok(())
}

#[test]
fn auto_index_groups_by_original_with_immich_and_honors_the_page_bound() -> Result<(), String> {
    let shell = Shell::new();
    let mut model = index_failure_model(&shell);
    let mut remote = shell.source.assets[0].clone();
    remote.key.provider = Provider::Immich;
    remote.key.scope = "server".into();
    remote.captured_at = Some(100.);
    remote.resources[0].name = "other-name.jpg".into();
    remote.immich_visibility = Some(suwop_repository::model::ImmichVisibility::Timeline);
    for i in 0..25 {
        let mut extra = model.state.snapshots[0].assets[0].clone();
        extra.key.asset_id = format!("extra-{i}");
        model.state.snapshots[0].assets.push(extra);
    }
    model.state.snapshots.push(LibrarySnapshot {
        provider: Provider::Immich,
        scope: "server".into(),
        assets: vec![remote.clone()],
        access: ScanAccess::Full,
        scanned_at: Some(1.),
    });
    let core = TestCore::catalog_only(model);
    let id = |key: &AssetKey| {
        core.catalog
            .read(|tx| tx.visible_id(key, true))
            .map_err(|e| e.to_string())
    };
    let local = &shell.source.assets[0].key;
    assert_ne!(id(local)?, id(&remote.key)?);
    let mut page = core.process_event(tick(false));
    assert_eq!(keys(&page, false)?.len(), 16);
    answer(&core, &mut page, 16, &shell.source.assets)?;
    assert_eq!(id(local)?, id(&remote.key)?);
    assert!(id(local)?.is_some());
    Ok(())
}

#[test]
fn auto_index_rechecks_a_previously_verified_edit_ahead_of_the_cursor() -> Result<(), String> {
    let mut shell = Shell::new();
    let mut model = index_failure_model(&shell);
    let mut verified = shell.source.assets[0].clone();
    verified.key.asset_id = "already-copied".into();
    model.state.snapshots[0].assets.push(verified.clone());
    shell.source.assets = model.state.snapshots[0].assets.clone();
    let core = TestCore::catalog_only(model);
    let mut first = core.process_event(tick(false));
    let pending = keys(&first, false)?.to_vec();
    assert_eq!(pending.len(), 2);
    answer(&core, &mut first, 1, &[])?;
    verified.revision = "favorite-changed".into();
    verified.is_favorite = true;
    shell.source.assets[2] = verified.clone();
    shell.source.assets[2].resources[0].sha1 = None;
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 110.,
            time_zone: None,
        },
    )?;
    assert!(!core.asset(&verified.key)?.fingerprints_complete());
    let mut changed = core.process_event(tick(false));
    assert_eq!(keys(&changed, false)?, std::slice::from_ref(&verified.key));
    answer(&core, &mut changed, 1, std::slice::from_ref(&verified))?;
    assert!(core.asset(&verified.key)?.fingerprints_complete());
    assert_eq!(
        keys(&core.process_event(tick(false)), false)?,
        &pending[1..]
    );
    Ok(())
}

#[test]
fn auto_index_commits_before_requesting_another_cloud_asset() -> Result<(), String> {
    let shell = Shell::new();
    let core = TestCore::catalog_only(index_failure_model(&shell));
    let expected = keys(&core.process_event(tick(false)), false)?.to_vec();
    assert_eq!(expected.len(), 2);
    let mut page = core.process_event(tick(true));
    assert_eq!(keys(&page, true)?, &expected[..1]);
    let mut original = shell.source.assets[0].clone();
    original.key = expected[0].clone();
    answer(&core, &mut page, 1, &[original])?;

    // PhotoKit can notify us while retrieving the next original.
    let mut second = core.process_event(tick(true));
    assert_eq!(keys(&second, true)?, &expected[1..]);
    core.catalog
        .write(|tx| tx.put_kv("change", &1, None))
        .map_err(|e| format!("{e:?}"))?;
    answer(&core, &mut second, 1, &[])?;
    assert!(core.asset(&expected[0])?.fingerprints_complete());
    assert_eq!(keys(&core.process_event(tick(true)), true)?, &expected[1..]);
    Ok(())
}

#[test]
fn auto_index_alternating_local_and_cloud_resume_independently() -> Result<(), String> {
    for first in [true, false] {
        let shell = Shell::new();
        let model = index_failure_model(&shell);
        let listing = model.state.snapshots[0].clone();
        let core = TestCore::catalog_only(model);
        let expected = keys(&core.process_event(tick(false)), false)?.to_vec();
        for network in [first, !first] {
            let mut page = core.process_event(tick(network));
            assert_eq!(keys(&page, network)?.first(), expected.first());
            answer(&core, &mut page, 1, &[])?;
        }
        let mut fresh = TestLibrary::with_catalog(core.catalog.clone());
        fresh.ready = true;
        fresh.access.grant(&listing);
        drop(core);
        let core = TestCore::resume(TestApp, fresh);
        for network in [first, !first] {
            let mut page = core.process_event(tick(network));
            assert_eq!(keys(&page, network)?, &expected[1..]);
            answer(&core, &mut page, 1, &[])?;
        }
        for network in [true, false] {
            assert!(core.process_event(tick(network)).is_empty());
        }
    }
    Ok(())
}

#[test]
fn auto_index_deferred_video_allows_smaller_asset_then_retries_after_recovery() -> Result<(), String>
{
    let shell = Shell::new();
    let core = TestCore::catalog_only(index_failure_model(&shell));
    let mut first = core.process_event(tick(true));
    let expected = keys(&first, true)?.to_vec();
    let [Effect::Io(request)] = first.as_mut_slice() else {
        return Err("missing cloud page".into());
    };
    core.resolve(
        request,
        ShellResponse {
            value: Some(json!({"visited": 1, "assets": [], "deferred": true})),
            error: None,
        },
    )
    .map_err(|e| e.to_string())?;
    let mut second = core.process_event(tick(true));
    assert_ne!(keys(&second, true)?, expected);
    answer(&core, &mut second, 1, &[])?;
    assert!(core.process_event(tick(true)).is_empty());
    let retry = core.process_event(Event::AutoIndex {
        network: true,
        now: 401.,
    });
    assert_eq!(keys(&retry, true)?, expected);
    Ok(())
}

#[test]
fn shared_index_only_defers_matching_automatic_reads_across_restart() -> Result<(), String> {
    use suwop_core::{query::shared_index::IndexExport, session::SessionSnapshot};
    let shell = Shell::new();
    let mut mac = index_failure_model(&shell);
    mac.state.snapshots[0].assets[0] = shell.source.assets[0].clone();
    let mac = TestCore::catalog_only(mac);
    let mut session = SessionSnapshot {
        ready: true,
        apple_ok: true,
        roster: vec![(Provider::Apple, "apple".into(), ScanAccess::Full)].into(),
        ..Default::default()
    };
    let export = IndexExport { after: 0 };
    let rows = mac
        .catalog
        .read(|tx| export.read(tx, &session, 0))
        .map_err(|e| e.to_string())?
        .rows;
    assert_eq!(rows.len(), 1);
    session.apple_ok = false;
    assert!(mac.catalog.read(|tx| export.read(tx, &session, 0)).is_err());
    session.apple_ok = true;
    let model = index_failure_model(&shell);
    let listing = model.state.snapshots[0].clone();
    let phone = TestCore::catalog_only(model);
    let mut tickets = rows;
    tickets[0].local = "second".into();
    let mut wrong = tickets[0].clone();
    wrong.local.clone_from(&listing.assets[0].key.asset_id);
    wrong.stamp.push('0');
    tickets.push(wrong);
    assert!(
        phone
            .process_event(Event::SharedIndex {
                rows: tickets,
                clear: false
            })
            .is_empty()
    );
    let page = phone
        .catalog
        .read(|tx| export.read(tx, &session, 0))
        .map_err(|e| e.to_string())?;
    assert_eq!(page.reused, 1);
    let key = listing.assets[1].key.clone();
    let reply = phone
        .catalog
        .read(|tx| suwop_core::query::AssetRecord { key }.read(tx, &session, 0))
        .map_err(|e| e.to_string())?;
    assert_eq!(reply.shared_index, Some(true));
    assert!(reply.asset.is_some_and(|a| !a.fingerprints_complete()));
    assert!(page.rows.is_empty());
    let mut fresh = TestLibrary::with_catalog(phone.catalog.clone());
    fresh.ready = true;
    fresh.access.grant(&listing);
    drop(phone);
    let phone = TestCore::resume(TestApp, fresh);
    for network in [false, true] {
        let work = phone.process_event(tick(network));
        assert_eq!(
            keys(&work, network)?,
            std::slice::from_ref(&listing.assets[0].key)
        );
    }
    assert!(
        phone
            .process_event(Event::SharedIndex {
                rows: vec![],
                clear: true
            })
            .is_empty()
    );
    assert_eq!(keys(&phone.process_event(tick(false)), false)?.len(), 2);
    Ok(())
}

#[test]
fn auto_index_rechecks_only_saturated_legacy_prefix_locally_once() -> Result<(), String> {
    for cloud_first in [true, false] {
        let shell = Shell::new();
        let mut model = index_failure_model(&shell);
        let mut tail = model.state.snapshots[0].assets[0].clone();
        tail.key.asset_id = "tail".into();
        model.state.snapshots[0].assets.push(tail);
        let listing = model.state.snapshots[0].clone();
        let core = TestCore::catalog_only(model);
        let expected = keys(&core.process_event(tick(false)), false)?.to_vec();
        let cloud = json!({"network":true,"after":2,"verified":2,"latest":130,"through":130,
            "changed":(3..=130).collect::<Vec<_>>(),"retry":500.0});
        let local = json!({"network":false,"after":3,"latest":3,"through":3,"retry":500.0});
        let (mut row, other) = if cloud_first {
            (cloud, local)
        } else {
            (local, cloud)
        };
        row["other"] = other;
        core.catalog
            .write(|tx| tx.put_kv("apple.index.v1", &row, None))
            .map_err(|e| e.to_string())?;
        let mut page = core.process_event(tick(false));
        assert_eq!(keys(&page, false)?, &expected[..2]);
        answer(&core, &mut page, 1, &[])?;
        let mut fresh = TestLibrary::with_catalog(core.catalog.clone());
        fresh.ready = true;
        fresh.access.grant(&listing);
        drop(core);
        let core = TestCore::resume(TestApp, fresh);
        let mut page = core.process_event(tick(false));
        assert_eq!(keys(&page, false)?, &expected[1..2]);
        let mut local = shell.source.assets[0].clone();
        local.key = expected[1].clone();
        answer(&core, &mut page, 1, &[local])?;
        assert!(core.asset(&expected[1])?.fingerprints_complete());
        assert!(core.process_event(tick(false)).is_empty());
        let saved = core
            .catalog
            .read(|tx| tx.kv::<serde_json::Value>("apple.index.v1"))
            .map_err(|e| e.to_string())?
            .ok_or("missing progress")?
            .value;
        for (before, after) in [(&row, &saved), (&row["other"], &saved["other"])] {
            for field in ["after", "latest", "through", "retry"] {
                assert_eq!(before[field], after[field]);
            }
        }
        assert_eq!(saved["recheck"]["visited"], 2);
        assert_eq!(saved["recheck"]["verified"], 1);
        let retry = core.process_event(Event::AutoIndex {
            network: false,
            now: 501.,
        });
        assert_eq!(
            keys(&retry, false)?,
            &[expected[0].clone(), expected[2].clone()]
        );
    }
    Ok(())
}

#[test]
fn auto_index_overflow_in_new_lane_and_empty_recheck_do_not_rewind() -> Result<(), String> {
    let mut shell = Shell::new();
    let model = index_failure_model(&shell);
    let mut listing = model.state.snapshots[0].assets.clone();
    let core = TestCore::catalog_only(model);
    let order = keys(&core.process_event(tick(false)), false)?.to_vec();
    let row = json!({"network":false,"after":1,"through":1,"latest":130,"retry":500.0,
        "changed":(3..=130).collect::<Vec<_>>()});
    core.catalog
        .write(|tx| tx.put_kv("apple.index.v1", &row, None))
        .map_err(|e| e.to_string())?;
    listing
        .iter_mut()
        .find(|a| a.key == order[1])
        .ok_or("missing")?
        .revision = "changed".into();
    shell.source.assets = listing;
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 105.,
            time_zone: None,
        },
    )?;
    let mut page = core.process_event(tick(false));
    assert_eq!(keys(&page, false)?, &order[1..]);
    core.catalog
        .write(|tx| tx.remove_assets(&order[1..]))
        .map_err(|e| e.to_string())?;
    answer(&core, &mut page, 1, &[])?;
    assert!(core.process_event(tick(false)).is_empty());
    let saved = core
        .catalog
        .read(|tx| tx.kv::<serde_json::Value>("apple.index.v1"))
        .map_err(|e| e.to_string())?
        .ok_or("missing progress")?
        .value;
    assert_eq!(saved["recheck"]["visited"], 0);
    assert_eq!(saved["recheck"]["after"], 2);
    assert_eq!(saved["after"], 1);
    Ok(())
}

fn cloud_recheck(through: i64) -> Event {
    Event::ScopedCloud {
        through,
        session: "test".into(),
    }
}

#[test]
fn auto_index_scoped_cloud_excludes_tail_and_does_not_enable_regular_cloud() -> Result<(), String> {
    let shell = Shell::new();
    let model = index_failure_model(&shell);
    let listing = model.state.snapshots[0].clone();
    let core = TestCore::catalog_only(model);
    let order = keys(&core.process_event(tick(false)), false)?.to_vec();
    assert!(core.process_event(cloud_recheck(1)).is_empty());
    let row = json!({"network":false,"after":2,"through":2,"latest":2,"retry":500.0,
        "recheck":{"through":1,"after":1,"cloud":1,"visited":1,"verified":0}});
    core.catalog
        .write(|tx| tx.put_kv("apple.index.v1", &row, None))
        .map_err(|e| e.to_string())?;
    for end in [-1, 0, 2] {
        assert!(core.process_event(cloud_recheck(end)).is_empty());
    }
    let mut page = core.process_event(cloud_recheck(1));
    assert_eq!(keys(&page, true)?, &order[..1]);
    assert!(
        matches!(&page[0],Effect::Io(req) if matches!(&req.operation,ShellOperation::AppleFingerprint{expected:Some(revision),..} if revision==&listing.assets[0].revision))
    );
    core.catalog
        .write(|tx| tx.put_kv("race", &true, None))
        .map_err(|e| e.to_string())?;
    answer(&core, &mut page, 1, &shell.source.assets)?;
    assert!(!core.asset(&order[0])?.fingerprints_complete());
    let mut fresh = TestLibrary::with_catalog(core.catalog.clone());
    fresh.ready = true;
    fresh.access.grant(&listing);
    drop(core);
    let core = TestCore::resume(TestApp, fresh);
    assert!(core.process_event(tick(false)).is_empty());
    let mut retry = core.process_event(cloud_recheck(1));
    assert_eq!(keys(&retry, true)?, &order[..1]);
    answer(&core, &mut retry, 1, &shell.source.assets)?;
    assert!(core.asset(&order[0])?.fingerprints_complete());
    assert!(!core.asset(&order[1])?.fingerprints_complete());
    assert!(core.process_event(cloud_recheck(1)).is_empty());
    Ok(())
}

#[test]
fn auto_index_scoped_cloud_does_not_follow_edits_or_incomplete_local_passes() -> Result<(), String>
{
    let mut shell = Shell::new();
    let model = index_failure_model(&shell);
    let mut listing = model.state.snapshots[0].assets.clone();
    let core = TestCore::catalog_only(model);
    let order = keys(&core.process_event(tick(false)), false)?.to_vec();
    let row = json!({"network":false,"after":2,"through":2,"latest":2,"retry":500.0,
        "recheck":{"through":2,"after":1,"cloud":1,"visited":1,"verified":0}});
    core.catalog
        .write(|tx| tx.put_kv("apple.index.v1", &row, None))
        .map_err(|e| e.to_string())?;
    assert!(core.process_event(cloud_recheck(2)).is_empty());
    let mut page = core.process_event(tick(false));
    assert_eq!(keys(&page, false)?, &order[1..]);
    answer(&core, &mut page, 1, &[])?;
    let mut page = core.process_event(cloud_recheck(2));
    assert_eq!(keys(&page, true)?, &order[..1]);
    listing[1].revision = "different".into();
    shell.source.assets = listing;
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 105.,
            time_zone: None,
        },
    )?;
    answer(&core, &mut page, 1, &[])?;
    let mut retry = core.process_event(cloud_recheck(2));
    assert_eq!(keys(&retry, true)?, &order[..1]);
    answer(&core, &mut retry, 1, &[])?;
    assert!(core.process_event(cloud_recheck(2)).is_empty());
    Ok(())
}

#[test]
fn auto_index_scoped_cloud_bounds_missing_callbacks_across_ticks() -> Result<(), String> {
    let core = TestCore::catalog_only(index_failure_model(&Shell::new()));
    let row = json!({"network":false,"after":2,"through":2,"latest":2,"retry":500.0,
        "recheck":{"through":2,"after":2,"cloud":2,"visited":2,"verified":0}});
    core.catalog
        .write(|tx| tx.put_kv("apple.index.v1", &row, None))
        .map_err(|e| e.to_string())?;
    for _ in 0..3 {
        let mut page = core.process_event(cloud_recheck(2));
        let [Effect::Io(request)] = page.as_mut_slice() else {
            return Err("expected retry".into());
        };
        core.resolve(
            request,
            ShellResponse {
                value: None,
                error: Some(ShellFailure::Cancelled),
            },
        )
        .map_err(|e| e.to_string())?;
    }
    assert!(core.process_event(cloud_recheck(2)).is_empty());
    assert!(core.process_event(tick(false)).is_empty());
    let next = core.process_event(Event::ScopedCloud {
        through: 2,
        session: "new launch".into(),
    });
    assert_eq!(keys(&next, true)?.len(), 1);
    Ok(())
}

#[test]
fn auto_index_scoped_cloud_defers_large_original_until_explicit_resume() -> Result<(), String> {
    let shell = Shell::new();
    let core = TestCore::catalog_only(index_failure_model(&shell));
    let order = keys(&core.process_event(tick(false)), false)?.to_vec();
    let row = json!({"network":false,"after":2,"through":2,"latest":2,"retry":500.0,
        "recheck":{"through":2,"after":2,"cloud":2,"visited":2,"verified":0}});
    core.catalog
        .write(|tx| tx.put_kv("apple.index.v1", &row, None))
        .map_err(|e| e.to_string())?;
    let mut first = core.process_event(cloud_recheck(2));
    let [Effect::Io(request)] = first.as_mut_slice() else {
        return Err("missing cloud page".into());
    };
    core.resolve(
        request,
        ShellResponse {
            value: Some(json!({"visited":1,"assets":[],"deferred":true})),
            error: None,
        },
    )
    .map_err(|e| e.to_string())?;
    let mut second = core.process_event(cloud_recheck(2));
    assert_eq!(keys(&second, true)?, &order[1..]);
    answer(&core, &mut second, 1, &shell.source.assets[1..])?;
    assert!(core.process_event(cloud_recheck(2)).is_empty());
    assert!(!core.asset(&order[0])?.fingerprints_complete());
    let retry = core.process_event(Event::ScopedCloud {
        through: 2,
        session: "resume".into(),
    });
    assert_eq!(keys(&retry, true)?, &order[..1]);
    Ok(())
}

#[test]
fn auto_index_scoped_cloud_budget_holds_do_not_exhaust_native_attempts() -> Result<(), String> {
    let shell = Shell::new();
    let core = TestCore::catalog_only(index_failure_model(&shell));
    let order = keys(&core.process_event(tick(false)), false)?.to_vec();
    let row = json!({"network":false,"after":2,"through":2,"latest":2,"retry":500.0,
        "recheck":{"through":2,"after":2,"cloud":2,"visited":2,"verified":0}});
    core.catalog
        .write(|tx| tx.put_kv("apple.index.v1", &row, None))
        .map_err(|e| e.to_string())?;
    for held in [true, false, true, true, false, true] {
        let mut page = core.process_event(cloud_recheck(2));
        assert_eq!(keys(&page, true)?, &order[..1]);
        let [Effect::Io(request)] = page.as_mut_slice() else {
            return Err("expected a retry".into());
        };
        let response = if held {
            ShellResponse {
                value: Some(json!({"visited":0,"assets":[],"held":true})),
                error: None,
            }
        } else {
            ShellResponse {
                value: None,
                error: Some(ShellFailure::Cancelled),
            }
        };
        core.resolve(request, response).map_err(|e| e.to_string())?;
    }
    let mut retry = core.process_event(cloud_recheck(2));
    assert_eq!(keys(&retry, true)?, &order[..1]);
    answer(&core, &mut retry, 1, &shell.source.assets)?;
    assert!(core.asset(&order[0])?.fingerprints_complete());
    Ok(())
}
