use super::*;
use suwop_core::{
    domain::{ImmichStackMembership, ImmichStackState},
    query::AssetRecord,
    session::SessionSnapshot,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const FP: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAA";
fn tick() -> Event {
    Event::AppleHints {
        scope: "server".into(),
    }
}
fn fixture(pair: bool) -> TestLibrary {
    let mut model = index_failure_model(&Shell::new());
    model.state.snapshots[0].assets.truncate(1);
    let apple = &mut model.state.snapshots[0].assets[0];
    apple.resources[0].id = "0:1".into();
    apple.resources[0].bytes = None;
    let mut remote = apple.clone();
    remote.key = AssetKey {
        provider: Provider::Immich,
        scope: "server".into(),
        asset_id: ID.into(),
    };
    remote.immich_stack = ImmichStackState::Unstacked;
    remote.immich_visibility = Some(suwop_repository::model::ImmichVisibility::Timeline);
    remote.resources[0].id = ID.into();
    remote.resources[0].sha1 = Some(SHA1.into());
    remote.resources[0].bytes = Some(12);
    let mut listing = common::snapshot(remote, ScanAccess::Full);
    if pair {
        let raw = PhotoResource {
            id: "1:4".into(),
            role: ResourceRole::RawImage,
            name: "test.dng".into(),
            bytes: None,
            sha1: None,
        };
        apple.resources.push(raw.clone());
        let mut second = listing.assets[0].clone();
        second.key.asset_id = OWNER.into();
        second.resources[0] = PhotoResource {
            id: OWNER.into(),
            sha1: Some("2".repeat(40)),
            bytes: Some(30),
            ..raw
        };
        listing.assets.push(second);
        for b in &mut listing.assets {
            b.immich_stack = ImmichStackState::Stacked;
            b.immich_stack_membership = Some(ImmichStackMembership {
                id: "group".into(),
                primary_asset_id: ID.into(),
                asset_count: 2,
            });
        }
    }
    model.state.snapshots.push(listing);
    model.model.session = Some(test_session("server"));
    model
}

fn hint(core: &TestCore, key: &AssetKey) -> Result<bool, String> {
    let s = SessionSnapshot {
        ready: true,
        apple_ok: true,
        immich: Some(("server".into(), test_session("server").version)),
        roster: vec![
            (Provider::Apple, "apple".into(), ScanAccess::Full),
            (Provider::Immich, "server".into(), ScanAccess::Full),
        ]
        .into(),
        ..Default::default()
    };
    core.catalog
        .read(|tx| {
            let reply = AssetRecord { key: key.clone() }.read(tx, &s, 0)?;
            assert!(reply.asset.is_some_and(|a| !a.fingerprints_complete()));
            Ok(reply.apple_hint == Some(true))
        })
        .map_err(|e| e.to_string())
}

fn answer(core: &TestCore, mut effects: Vec<Effect>, value: Value) -> Result<Vec<Effect>, String> {
    let [Effect::Io(req)] = effects.as_mut_slice() else {
        return Err("expected single fingerprint request".into());
    };
    let ShellOperation::AppleHint { key, request, .. } = &req.operation else {
        return Err("unexpected I/O".into());
    };
    let auth = request
        .ordinary_content_authorization
        .as_ref()
        .ok_or("no grant")?;
    assert_eq!(auth.source_keys.len(), 2);
    assert_eq!(auth.source_keys[0], *key);
    assert_eq!(auth.source_keys[1].provider, Provider::Immich);
    assert!(request.url.ends_with("/original?edited=false"));
    core.resolve(
        req,
        ShellResponse {
            value: Some(value),
            error: None,
        },
    )
    .map_err(|e| e.to_string())
}
fn jpeg() -> Value {
    json!({"apple":FP,"remote":FP,"sha1":SHA1,"bytes":12})
}

#[test]
fn pair_hint_never_grants_presence_and_survives_restart() -> Test {
    let model = fixture(true);
    let snapshots = model.state.snapshots.clone();
    let key = &snapshots[0].assets[0].key;
    let core = TestCore::catalog_only(model);
    assert!(
        core.process_event(Event::AppleHints {
            scope: "other".into()
        })
        .is_empty()
    );
    let raw = answer(&core, core.process_event(tick()), jpeg())?;
    assert!(!hint(&core, key)?);
    assert!(
        answer(
            &core,
            raw,
            json!({"apple":FP,"remote":FP,"sha1":"2".repeat(40),"bytes":30})
        )?
        .is_empty()
    );
    assert!(hint(&core, key)?);
    let mut fresh = TestLibrary::with_catalog(core.catalog.clone());
    fresh.ready = true;
    fresh.session = Some(test_session("server"));
    for s in &snapshots {
        fresh.access.grant(s);
    }
    let resumed = TestCore::resume(TestApp, fresh);
    assert!(hint(&resumed, key)?);
    assert!(resumed.process_event(tick()).is_empty());
    assert!(resumed.process_event(tick()).is_empty());
    resumed
        .catalog
        .write(|tx| tx.remove_assets(&[snapshots[1].assets[1].key.clone()]))
        .map_err(|e| format!("{e:?}"))?;
    assert!(!hint(&resumed, key)?);
    Ok(())
}

#[test]
fn reject_missing_conflicting_or_stale_parts() -> Test {
    for bad in [
        Value::Null,
        json!({"apple":FP,"remote":"different","sha1":SHA1,"bytes":12}),
        json!({"apple":FP,"remote":FP,"sha1":"2".repeat(40),"bytes":12}),
        json!({"apple":FP,"remote":FP,"sha1":SHA1,"bytes":10}),
        json!({"apple":"","remote":"","sha1":SHA1,"bytes":12}),
    ] {
        let model = fixture(false);
        let key = model.state.snapshots[0].assets[0].key.clone();
        let core = TestCore::catalog_only(model);
        answer(&core, core.process_event(tick()), bad)?;
        assert!(!hint(&core, &key)?);
    }
    let model = fixture(false);
    let key = model.state.snapshots[0].assets[0].key.clone();
    let core = TestCore::catalog_only(model);
    let request = core.process_event(tick());
    core.apple_generation
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    answer(&core, request, jpeg())?;
    assert!(!hint(&core, &key)?);
    assert_eq!(core.process_event(tick()).len(), 1);
    Ok(())
}

#[test]
fn no_download_for_split_stack_or_ambiguous_or_limited_sources() {
    for mode in 0..5 {
        let mut model = fixture(true);
        let snapshots = &mut model.state.snapshots;
        match mode {
            0 => snapshots[1].assets[1].immich_stack_membership = None,
            1 | 2 => {
                let assets = &mut snapshots[mode - 1].assets;
                let mut extra = assets[0].clone();
                extra.key.asset_id = "extra".into();
                assets.push(extra);
            }
            3 => snapshots[0].access = ScanAccess::Limited,
            _ => snapshots[1].assets[0].inventory_complete = false,
        }
        let core = TestCore::catalog_only(model);
        assert!(core.process_event(tick()).is_empty());
    }
}

#[test]
fn an_unavailable_original_never_confirms_a_pair_and_is_revisited_next_pass() -> Test {
    for status in [404, 410, 500] {
        let model = fixture(true);
        let key = model.state.snapshots[0].assets[0].key.clone();
        let core = TestCore::catalog_only(model);
        let raw = answer(&core, core.process_event(tick()), jpeg())?;
        answer(&core, raw, json!({"status":status}))?;
        assert!(!hint(&core, &key)?);
        assert!(core.process_event(tick()).is_empty(), "finish the pass");
        assert_eq!(core.process_event(tick()).len(), 1, "revisit deferred");
    }
    Ok(())
}

#[test]
fn transient_or_authorization_failure_never_advances_hint_cursor() -> Test {
    for status in [200, 401, 403, 429, 502, 503, 504] {
        let core = TestCore::catalog_only(fixture(false));
        answer(&core, core.process_event(tick()), json!({"status":status}))?;
        assert_eq!(core.process_event(tick()).len(), 1);
    }
    Ok(())
}

#[test]
fn repeated_rejections_stop_at_the_same_position_even_after_restart() -> Test {
    let mut model = fixture(false);
    for i in 2..=3 {
        for snapshot in &mut model.state.snapshots {
            let mut a = snapshot.assets[0].clone();
            a.key.asset_id = format!("00000000-0000-4000-8000-{i:012}");
            if a.key.provider == Provider::Immich {
                a.resources[0].id.clone_from(&a.key.asset_id);
            }
            a.resources[0].name = format!("unique-{i}.jpg");
            snapshot.assets.push(a);
        }
    }
    let snapshots = model.state.snapshots.clone();
    let core = TestCore::catalog_only(model);
    for _ in 0..2 {
        answer(&core, core.process_event(tick()), json!({"status":500}))?;
    }
    let mut fresh = TestLibrary::with_catalog(core.catalog.clone());
    fresh.ready = true;
    fresh.session = Some(test_session("server"));
    for s in &snapshots {
        fresh.access.grant(s);
    }
    let resumed = TestCore::resume(TestApp, fresh);
    answer(
        &resumed,
        resumed.process_event(tick()),
        json!({"status":500}),
    )?;
    answer(&resumed, resumed.process_event(tick()), jpeg())?;
    assert!(resumed.process_event(tick()).is_empty());
    assert_eq!(resumed.process_event(tick()).len(), 1);
    Ok(())
}
