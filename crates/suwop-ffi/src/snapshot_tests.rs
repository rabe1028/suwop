//! Envelope equivalence for raw view serialization, and a synthetic snapshot benchmark.
use super::*;
use std::time::{Duration, Instant};
use suwop_core::{
    app::TestLibrary as Model,
    domain::{
        AppleVisibility, AssetKey, ImmichStackState, LibrarySnapshot, Provider, ScanAccess,
        StoredAsset,
    },
};

mod index_cost;

fn asset(index: u32) -> StoredAsset {
    StoredAsset {
        key: AssetKey {
            provider: Provider::Apple,
            scope: "apple".into(),
            asset_id: format!("photo-{index:06}"),
        },
        name: format!("IMG_{index:06}.HEIC \"quoted\" \u{65e5}\u{672c}"),
        revision: format!("r{index}"),
        apple_visibility: AppleVisibility::Visible,
        immich_parent_revision: None,
        immich_visibility: None,
        immich_stack: ImmichStackState::Unknown,
        immich_stack_membership: None,
        captured_at: None,
        modified_at: None,
        resources: vec![],
        is_favorite: index.is_multiple_of(7),
        latitude: Some(35.0 + f64::from(index) / 3.0e4),
        longitude: Some(139.0 - f64::from(index) / 7.0e4),
        inventory_complete: true,
        is_offline: false,
        deletion_blockers: vec![],
    }
}

fn model(count: u32) -> Model {
    let mut model = Model::default();
    model.state.apple_scope = "apple".into();
    model.state.snapshots = vec![LibrarySnapshot {
        provider: Provider::Apple,
        scope: "apple".into(),
        assets: (0..count).map(asset).collect(),
        access: ScanAccess::Full,
        scanned_at: None,
    }];
    model
}

fn install(mut model: Model) -> Result<u64, String> {
    model.ready = true;
    for s in &model.state.snapshots {
        model.access.grant(s);
    }
    model
        .catalog
        .write(|tx| {
            for s in &model.state.snapshots {
                let scope = tx.scope(s.provider, &s.scope)?;
                let scan = tx.begin_scan(scope)?;
                for batch in s.assets.chunks(100) {
                    tx.scan_batch(scan, batch, &[])?;
                }
            }
            tx.set_apple_gate(true)?;
            Ok(())
        })
        .map_err(|_| "fixture")?;
    for p in &model.state.protected_entries {
        model.protection.denied.insert(p.key.clone());
    }
    let reader = query::Reader::new(&model);
    register(model.model, Some(reader))
}
fn read_asset(handle: u64, key: &AssetKey) -> Result<Value, String> {
    let reader = query::lookup(handle).ok_or("reader")?;
    let raw = reader
        .read(
            23,
            &serde_json::to_vec(&json!({"key":key})).map_err(|_| "key")?,
        )
        .map_err(|_| "read")?;
    let value: Value = serde_json::from_slice(&raw).map_err(|_| "reply")?;
    Ok(value["value"]["asset"].clone())
}

fn call(handle: u64, action: u32, input: &str) -> Result<String, String> {
    let input = CString::new(input).map_err(|e| e.to_string())?;
    // SAFETY: a live NUL-terminated string is passed and the result is freed once below.
    let pointer = unsafe { suwop_call(handle, action, input.as_ptr()) };
    if pointer.is_null() {
        return Err("null envelope".into());
    }
    // SAFETY: `pointer` is the live allocation returned above.
    let text = unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .map(str::to_owned)
        .map_err(|e| e.to_string());
    // SAFETY: freed exactly once.
    unsafe { suwop_free(pointer) };
    text
}

/// The envelope as produced before raw splicing: parse into `Value`, wrap, re-serialize.
fn legacy_envelope(output: &[u8]) -> Result<String, String> {
    let value: Value = serde_json::from_slice(output).map_err(|e| e.to_string())?;
    Ok(json!({"value":value}).to_string())
}

fn bridge_bytes(handle: u64, action: u32, input: &str) -> Result<Vec<u8>, String> {
    with_runtime(handle, |runtime| {
        let mut output = Vec::new();
        match action {
            2 => runtime.bridge.view(&mut output),
            _ => runtime.bridge.update(input.as_bytes(), &mut output),
        }
        .map_err(|e| e.to_string())?;
        Ok(output)
    })
    .map_err(CallFailure::into_message)
}

fn query_is_clear(handle: u64) -> Result<bool, String> {
    with_runtime(handle, |runtime| {
        Ok(runtime.query.lock().map_err(|_| "query lock")?.is_none())
    })
    .map_err(CallFailure::into_message)
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

#[test]
fn raw_view_envelope_is_json_equivalent_to_the_value_roundtrip() -> Result<(), String> {
    let handle = install(model(257))?;
    let envelope = call(handle, 2, "")?;
    let raw = bridge_bytes(handle, 2, "")?;
    assert!(envelope.starts_with(&format!(
        "{{\"value\":{},",
        std::str::from_utf8(&raw).map_err(|_| "utf8")?
    )));
    let decoded = parse(&envelope)?;
    assert_eq!(decoded["value"], parse(&legacy_envelope(&raw)?)?["value"]);
    assert!(decoded["catalogSeq"].is_number());
    assert!(
        decoded["value"].is_object(),
        "library view must stay an object"
    );
    assert!(!envelope.contains("IMG_000256"));
    assert_eq!(
        read_asset(handle, &asset(256).key)?["name"],
        asset(256).name
    );
    let empty = install(model(0))?;
    assert_eq!(parse(&call(empty, 2, "")?)?["value"], decoded["value"]);
    suwop_drop(empty);
    suwop_drop(handle);
    Ok(())
}

#[test]
fn raw_view_keeps_exact_floats_that_the_value_roundtrip_perturbed() -> Result<(), String> {
    // serde_json's default (non float_roundtrip) parser is not correctly rounded, so the
    // former parse/re-serialize moved some coordinates by one ULP before Swift saw them.
    let handle = install(model(18))?;
    let value = read_asset(handle, &asset(17).key)?;
    assert_eq!(value["longitude"].as_f64(), asset(17).longitude);
    assert!(!call(handle, 2, "")?.contains("138.99975714285713"));
    suwop_drop(handle);
    Ok(())
}

#[test]
fn authority_projections_keep_contract_and_reset_the_query() -> Result<(), String> {
    let handle = install(model(3))?;
    let keys = json!([
        {"provider":"apple","scope":"apple","assetID":"photo-000001"},
        {"provider":"apple","scope":"apple","assetID":"missing"}
    ]);
    let ordinary = parse(&call(handle, 16, &keys.to_string())?)?;
    let progress = parse(&call(handle, 17, "")?)?;
    assert!(
        query_is_clear(handle)?,
        "selection must not leak into the next view"
    );
    assert!(ordinary["value"]["revision"].is_string());
    assert!(ordinary["value"]["keys"].is_array());
    assert_eq!(progress["value"]["version"], "0:0:0:0:0:0");
    assert!(progress["value"]["progress"].is_null());
    // After the selections, the default view is the library again.
    assert!(
        parse(&call(handle, 2, "")?)?["value"]
            .get("version")
            .is_none()
    );
    suwop_drop(handle);
    Ok(())
}

#[test]
fn errors_and_utilities_keep_their_exact_envelopes() -> Result<(), String> {
    let handle = install(model(1))?;
    assert_eq!(
        call(u64::MAX, 2, "")?,
        r#"{"error":"Invalid core handle","inputRejected":false,"runtimeRetired":true}"#
    );
    assert_eq!(
        call(handle, 99, "")?,
        r#"{"error":"Unknown bridge action","inputRejected":false,"catalogSeq":1}"#
    );
    assert_eq!(
        call(u64::MAX, 99, "")?,
        r#"{"error":"Invalid core handle","inputRejected":false,"runtimeRetired":true}"#
    );
    let rejected = parse(&call(handle, 16, "not json")?)?;
    assert_eq!(rejected["inputRejected"], false);
    assert!(rejected["error"].is_string());
    let oversized = "x".repeat(16 * 1024 * 1024 + 1);
    assert_eq!(
        parse(&call(handle, 2, &oversized)?)?,
        json!({"inputRejected": true, "error": input_limits::ERROR,"catalogSeq":1})
    );
    assert_eq!(
        parse(&call(0, 29, "null")?)?,
        json!({"value":suwop_core::workflow::APPLE_HISTORY_ENABLED})
    );
    let same = json!({"first":"https://a.example/x","second":"https://a.example/y"});
    assert_eq!(call(0, 6, &same.to_string())?, r#"{"value":true}"#);
    assert_eq!(
        call(0, 11, r#"{"width":4,"height":3}"#)?,
        r#"{"value":null}"#
    );
    suwop_drop(handle);
    Ok(())
}

#[test]
fn update_effects_still_record_scan_replies() -> Result<(), String> {
    let handle = install(Model::default())?;
    call(handle, 0, r#"{"type":"initialize","scope":"apple"}"#)?;
    let effects = parse(&call(
        handle,
        0,
        r#"{"type":"refresh","permission":false,"now":0}"#,
    )?)?;
    let issued = |kind: &str| {
        effects["value"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|effect| effect["effect"]["Io"]["type"] == kind)
    };
    let recorded = with_runtime(handle, |runtime| Ok(runtime.scan_replies.clone()))
        .map_err(CallFailure::into_message)?;
    assert!(issued("appleScanOpen"), "refresh must issue a bounded scan");
    assert!(!recorded.is_empty(), "scan reply ids must be remembered");
    let mut expected = BTreeSet::new();
    input_limits::remember_replies(&mut expected, &effects["value"]);
    assert_eq!(recorded, expected);
    suwop_drop(handle);
    Ok(())
}

/// Deterministic synthetic comparison; run with
/// Set `SUWOP_BENCH_REPORT` to an absolute JSON output path, then run
/// `cargo test -p suwop-ffi --release snapshot_serialization -- --ignored`.
#[test]
#[ignore = "microbenchmark"]
fn snapshot_serialization_benchmark() -> Result<(), String> {
    let count = std::env::var("SUWOP_BENCH_ASSETS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(88_000);
    let handle = install(model(count))?;
    let best = |f: &mut dyn FnMut() -> Result<usize, String>| -> Result<(Duration, usize), String> {
        let mut best = Duration::MAX;
        let mut bytes = 0;
        for _ in 0..5 {
            let start = Instant::now();
            bytes = f()?;
            best = best.min(start.elapsed());
        }
        Ok((best, bytes))
    };
    let (view, view_bytes) = best(&mut || Ok(bridge_bytes(handle, 2, "")?.len()))?;
    let (legacy, legacy_bytes) =
        best(&mut || Ok(legacy_envelope(&bridge_bytes(handle, 2, "")?)?.len()))?;
    let (raw, raw_bytes) = best(&mut || Ok(call(handle, 2, "")?.len()))?;
    let report = json!({
        "assets": count, "repetitions": 5, "statistic": "minimum",
        "view_bytes": view_bytes, "legacy_bytes": legacy_bytes, "raw_bytes": raw_bytes,
        "view_seconds": view.as_secs_f64(), "legacy_seconds": legacy.as_secs_f64(),
        "raw_seconds": raw.as_secs_f64(),
        "scope": "Same current core: legacy JSON envelope roundtrip versus direct envelope. Not whole sync."
    });
    let path = std::env::var_os("SUWOP_BENCH_REPORT").map_or_else(
        || {
            std::env::temp_dir().join(format!(
                "suwop-snapshot-benchmark-{}.json",
                std::process::id()
            ))
        },
        std::path::PathBuf::from,
    );
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    suwop_drop(handle);
    Ok(())
}

#[test]
fn mixed_provider_snapshot_preserves_denial_projection_and_nested_metadata() -> Result<(), String> {
    let mut state = model(3);
    let mut remote = state.state.snapshots[0].clone();
    remote.provider = Provider::Immich;
    remote.scope = "remote".into();
    for asset in &mut remote.assets {
        asset.key.provider = Provider::Immich;
        asset.key.scope = "remote".into();
        asset.immich_visibility = Some(suwop_core::immich_visibility::ImmichVisibility::Timeline);
    }
    state.protection.denied.insert(remote.assets[0].key.clone());
    state
        .state
        .protected_entries
        .push(suwop_core::protection::PersistentProtectedEntry {
            id: "persisted-denial".into(),
            key: remote.assets[1].key.clone(),
        });
    state.state.snapshots.push(remote);
    let handle = install(state)?;
    let raw = bridge_bytes(handle, 2, "")?;
    let current = parse(&call(handle, 2, "")?)?;
    assert_eq!(current["value"], parse(&legacy_envelope(&raw)?)?["value"]);
    assert!(current["value"].get("state").is_none());
    assert!(current["value"].get("previewChoices").is_none());
    assert!(current["value"].get("metadataTargets").is_none());
    for i in 0..3 {
        let mut key = asset(i).key;
        key.provider = Provider::Immich;
        key.scope = "remote".into();
        let row = read_asset(handle, &key)?;
        assert_eq!(row.is_null(), i != 2);
        if i == 2 {
            assert_eq!(row["resources"], json!(asset(2).resources));
        }
    }
    suwop_drop(handle);
    Ok(())
}

fn guarded_model() -> Model {
    let mut state = model(5);
    // A hidden Apple asset stays in published snapshots but never becomes a photo.
    state.state.snapshots[0].assets[4].apple_visibility = AppleVisibility::Hidden;
    let mut remote = state.state.snapshots[0].clone();
    remote.provider = Provider::Immich;
    remote.scope = "remote".into();
    remote.assets.truncate(4);
    for asset in &mut remote.assets {
        asset.key.provider = Provider::Immich;
        asset.key.scope = "remote".into();
        asset.immich_visibility = Some(suwop_core::immich_visibility::ImmichVisibility::Timeline);
    }
    state.protection.denied.insert(remote.assets[0].key.clone());
    state
        .state
        .protected_entries
        .push(suwop_core::protection::PersistentProtectedEntry {
            id: "persisted-denial".into(),
            key: remote.assets[1].key.clone(),
        });
    state.state.snapshots.push(remote);
    state
}

#[test]
fn retired_view_actions_cannot_return_an_asset_table() -> Result<(), String> {
    let handle = install(guarded_model())?;
    for action in [18, 25] {
        let reply = parse(&call(handle, action, "")?)?;
        assert_eq!(reply["error"], "Unknown bridge action");
        assert!(reply.get("value").is_none());
    }
    suwop_drop(handle);
    Ok(())
}

#[test]
fn retired_presentation_actions_reject_fixture_import_and_comparison() -> Result<(), String> {
    let handle = install(model(1))?;
    for action in [26, 27] {
        let reply = parse(&call(handle, action, "{}")?)?;
        assert_eq!(reply["error"], "Unknown bridge action");
    }
    suwop_drop(handle);
    Ok(())
}

#[test]
fn parent_lookup_token_is_optional_and_lossless_across_view_wires() -> Result<(), String> {
    let raw = json!({"id":"11111111-1111-4111-8111-111111111111","ownerId":"22222222-2222-4222-8222-222222222222","type":"IMAGE","originalFileName":"generated.png","checksum":"a".repeat(40),"fileCreatedAt":"2026-01-01T00:00:00Z","fileModifiedAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","isFavorite":false,"isOffline":false,"isTrashed":false,"visibility":"timeline"});
    let asset: suwop_core::immich::Asset =
        serde_json::from_value(raw).map_err(|e| e.to_string())?;
    let record = asset.record("remote", None, None);
    for legacy in [false, true] {
        let mut value = serde_json::to_value(&record).map_err(|e| e.to_string())?;
        if legacy {
            value
                .as_object_mut()
                .ok_or("record")?
                .remove("immichParentRevision");
        }
        let restored: StoredAsset = serde_json::from_value(value).map_err(|e| e.to_string())?;
        assert_eq!(restored.immich_parent_revision.is_none(), legacy);
        let mut state = guarded_model();
        state.state.snapshots[1].assets = vec![restored];
        state.protection.denied.clear();
        state.state.protected_entries.clear();
        let handle = install(state)?;
        let remote = read_asset(handle, &record.key)?;
        assert_eq!(remote["revision"], record.revision);
        assert_eq!(remote["immichParentRevision"].is_null(), legacy);
        if !legacy {
            assert_eq!(
                remote["immichParentRevision"].as_str(),
                record.immich_parent_revision.as_deref()
            );
        }
        suwop_drop(handle);
    }
    Ok(())
}

#[test]
fn denied_assets_are_absent_from_the_view() -> Result<(), String> {
    let handle = install(guarded_model())?;
    let full = parse(&call(handle, 2, "")?)?;
    assert!(full["value"].get("photos").is_none());
    assert!(full["value"].get("ordinaryContentKeys").is_none());
    for i in 0..4 {
        let mut key = asset(i).key;
        key.provider = Provider::Immich;
        key.scope = "remote".into();
        assert_eq!(read_asset(handle, &key)?.is_null(), i < 2);
    }
    suwop_drop(handle);
    Ok(())
}

#[test]
fn rejected_selection_resets_and_keeps_action_two_unchanged() -> Result<(), String> {
    let handle = install(model(3))?;
    let before = call(handle, 2, "")?;
    assert!(parse(&call(handle, 18, "")?)?.get("error").is_some());
    assert!(query_is_clear(handle)?);
    assert_eq!(call(handle, 2, "")?, before);
    assert_eq!(
        call(u64::MAX, 18, "")?,
        r#"{"error":"Invalid core handle","inputRejected":false,"runtimeRetired":true}"#
    );
    suwop_drop(handle);
    Ok(())
}

#[test]
fn signed_zero_survives_asset_serialization() -> Result<(), String> {
    let base = asset(0);
    let mut negative_zero = base.clone();
    negative_zero.latitude = Some(-0.0);
    let mut positive_zero = base.clone();
    positive_zero.latitude = Some(0.0);
    for asset in [negative_zero, positive_zero] {
        let wire = serde_json::to_vec(&asset).map_err(|e| e.to_string())?;
        let decoded: StoredAsset = serde_json::from_slice(&wire).map_err(|e| e.to_string())?;
        assert_eq!(
            decoded.latitude.map(f64::to_bits),
            asset.latitude.map(f64::to_bits)
        );
    }
    Ok(())
}
