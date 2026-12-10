//! Envelope equivalence for raw view serialization, and a synthetic snapshot benchmark.
use super::*;
use std::time::{Duration, Instant};
use suwop_core::{
    app::Model,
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

fn install(model: Model) -> Result<u64, String> {
    register_core(model)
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
    assert_eq!(envelope.as_bytes(), value_envelope(&raw).as_slice());
    let decoded = parse(&envelope)?;
    assert_eq!(decoded, parse(&legacy_envelope(&raw)?)?);
    assert_eq!(decoded.as_object().map(serde_json::Map::len), Some(1));
    assert!(
        decoded["value"].is_object(),
        "library view must stay an object"
    );
    // The synthetic catalog reaches the serialized view (escapes and non-ASCII included).
    assert!(envelope.contains(r#"IMG_000256.HEIC \"quoted\" 日本"#));
    suwop_drop(handle);
    Ok(())
}

#[test]
fn raw_view_keeps_exact_floats_that_the_value_roundtrip_perturbed() -> Result<(), String> {
    // serde_json's default (non float_roundtrip) parser is not correctly rounded, so the
    // former parse/re-serialize moved some coordinates by one ULP before Swift saw them.
    let handle = install(model(18))?;
    let raw = bridge_bytes(handle, 2, "")?;
    let exact = "138.99975714285713";
    assert_eq!(
        asset(17).longitude.map(|v| v.to_string()).as_deref(),
        Some(exact)
    );
    assert!(call(handle, 2, "")?.contains(exact));
    assert!(
        std::str::from_utf8(&raw)
            .map_err(|e| e.to_string())?
            .contains(exact)
    );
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
        r#"{"error":"Unknown bridge action","inputRejected":false}"#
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
        json!({"inputRejected": true, "error": input_limits::ERROR})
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
fn update_effects_still_record_bulk_replies() -> Result<(), String> {
    let handle = install(Model::default())?;
    let effects = parse(&call(
        handle,
        0,
        r#"{"type":"initialize","scope":"apple"}"#,
    )?)?;
    let issued = |kind: &str| {
        effects["value"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|effect| effect["effect"]["Io"]["type"] == kind)
    };
    let recorded = with_runtime(handle, |runtime| Ok(runtime.bulk_replies.clone()))
        .map_err(CallFailure::into_message)?;
    assert!(
        issued("readState"),
        "initialize must issue the bulk state read"
    );
    assert!(!recorded.is_empty(), "bulk reply ids must be remembered");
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
    let (compact, compact_bytes) = best(&mut || Ok(call(handle, 18, "")?.len()))?;
    let report = json!({
        "assets": count, "repetitions": 5, "statistic": "minimum",
        "view_bytes": view_bytes, "legacy_bytes": legacy_bytes, "raw_bytes": raw_bytes,
        "compact_bytes": compact_bytes,
        "view_seconds": view.as_secs_f64(), "legacy_seconds": legacy.as_secs_f64(),
        "raw_seconds": raw.as_secs_f64(), "compact_seconds": compact.as_secs_f64(),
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
    assert_eq!(current, parse(&legacy_envelope(&raw)?)?);
    let assets = current["value"]["state"]["snapshots"][1]["assets"]
        .as_array()
        .ok_or("remote assets")?;
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0]["key"]["assetID"], "photo-000002");
    assert!(current["value"]["previewChoices"].is_object());
    assert!(current["value"]["metadataTargets"].is_object());
    suwop_drop(handle);
    Ok(())
}

/// Substitute table indexes back on the JSON wire form, exactly as the shell does.
fn expand_wire(compact: &Value) -> Result<Value, String> {
    let table = compact["assets"].as_array().ok_or("asset table")?;
    let resolve = |indexes: &Value| -> Result<Value, String> {
        indexes
            .as_array()
            .ok_or("indexes")?
            .iter()
            .map(|i| {
                i.as_u64()
                    .and_then(|i| table.get(usize::try_from(i).ok()?))
                    .cloned()
                    .ok_or_else(|| "index out of range".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    };
    let mut view = compact["view"].clone();
    for (field, path) in [
        ("snapshotAssets", "/state/snapshots"),
        ("photoAssets", "/photos"),
    ] {
        let lists = compact[field].as_array().ok_or("index lists")?;
        let rows = view
            .pointer_mut(path)
            .and_then(Value::as_array_mut)
            .ok_or("rows")?;
        if rows.len() != lists.len() {
            return Err("row count".into());
        }
        for (row, indexes) in rows.iter_mut().zip(lists) {
            if row["assets"] != json!([]) {
                return Err("placeholder must be empty".into());
            }
            row["assets"] = resolve(indexes)?;
        }
    }
    Ok(view)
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
fn compact_view_expands_to_the_exact_full_view() -> Result<(), String> {
    let fixtures: [fn() -> Model; 3] = [|| model(0), || model(257), guarded_model];
    for fixture in fixtures {
        let handle = install(fixture())?;
        let full = parse(&call(handle, 2, "")?)?;
        let compact = parse(&call(handle, 18, "")?)?;
        assert_eq!(
            expand_wire(&compact["value"])?,
            full["value"],
            "compact wire must be lossless"
        );
        // The asset table is exactly the set of copies in the full view: nothing extra.
        let mut copies: Vec<&Value> = full["value"]["state"]["snapshots"]
            .as_array()
            .into_iter()
            .chain(full["value"]["photos"].as_array())
            .flatten()
            .flat_map(|row| row["assets"].as_array().into_iter().flatten())
            .collect();
        copies.dedup();
        let table = compact["value"]["assets"].as_array().ok_or("table")?;
        assert!(table.iter().all(|asset| copies.contains(&asset)));
        suwop_drop(handle);
    }
    Ok(())
}

#[test]
fn presentation_changes_are_relative_to_the_displayed_not_last_requested_revision()
-> Result<(), String> {
    use crate::presentation::{suwop_presentation_drop, suwop_presentation_new};
    let handle = install(model(1))?;
    let [displayed, skipped, incoming] = [
        suwop_presentation_new(),
        suwop_presentation_new(),
        suwop_presentation_new(),
    ];
    let take = |id: u64| parse(&call(handle, 25, &json!(id.to_string()).to_string())?);
    let displayed_view = take(displayed)?;
    assert_eq!(
        expand_wire(&displayed_view["value"])?,
        parse(&call(handle, 2, "")?)?["value"]
    );
    let _ = call(handle, 0, r#"{"type":"appleChanged"}"#)?;
    assert!(
        take(skipped)?["value"]["photoAssets"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    assert_eq!(take(skipped)?["value"], Value::Null);
    let _ = take(incoming)?;
    suwop_drop(handle);
    let changes = |previous: u64| {
        parse(&call(
            0,
            26,
            &json!({
                "previous": previous.to_string(),
                "current": incoming.to_string(),
            })
            .to_string(),
        )?)
    };
    assert_eq!(
        changes(displayed)?["value"],
        json!({
            "ordinaryContent": true,
            "protectedContent": false,
            "thumbnails": true,
            "redactError": true
        })
    );
    assert_eq!(
        changes(skipped)?["value"],
        json!({
            "ordinaryContent": false,
            "protectedContent": false,
            "thumbnails": false,
            "redactError": false
        })
    );
    suwop_presentation_drop(displayed);
    assert!(changes(displayed)?["error"].is_string());
    suwop_presentation_drop(skipped);
    suwop_presentation_drop(incoming);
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
        let full = parse(&call(handle, 2, "")?)?;
        let compact = parse(&call(handle, 18, "")?)?;
        assert_eq!(expand_wire(&compact["value"])?, full["value"]);
        let remote = &full["value"]["state"]["snapshots"][1]["assets"][0];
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
fn compact_table_never_carries_denied_or_unpublished_assets() -> Result<(), String> {
    let handle = install(guarded_model())?;
    let full = parse(&call(handle, 2, "")?)?;
    let compact = parse(&call(handle, 18, "")?)?;
    let ids = |assets: &Value| -> Vec<String> {
        assets
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                let field = |name: &str| a["key"][name].as_str().unwrap_or_default().to_owned();
                format!("{}|{}", field("scope"), field("assetID"))
            })
            .collect()
    };
    let table = ids(&compact["value"]["assets"]);
    for denied in ["remote|photo-000000", "remote|photo-000001"] {
        assert!(!table.iter().any(|id| id == denied), "{denied} leaked");
    }
    let published = ids(&full["value"]["state"]["snapshots"][1]["assets"]);
    assert_eq!(
        published,
        vec!["remote|photo-000002", "remote|photo-000003"]
    );
    // Positive control: the same lookup finds the published remote assets in the table.
    for id in &published {
        assert_eq!(table.iter().filter(|entry| *entry == id).count(), 1);
    }
    // The hidden Apple asset is published exactly as the full view publishes it.
    let hidden = "apple|photo-000004";
    let hidden_published = ids(&full["value"]["state"]["snapshots"][0]["assets"])
        .iter()
        .filter(|id| *id == hidden)
        .count();
    assert_eq!(
        table.iter().filter(|id| *id == hidden).count(),
        hidden_published
    );
    // Every photo copy reuses its snapshot entry instead of a second full asset.
    let photos = full["value"]["photos"].as_array().ok_or("photos")?;
    let snapshot_copies: usize = compact["value"]["snapshotAssets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| s.as_array().map_or(0, Vec::len))
        .sum();
    assert_eq!(table.len(), snapshot_copies);
    assert_ne!(photos, &Vec::<Value>::new());
    suwop_drop(handle);
    Ok(())
}

#[test]
fn compact_selection_resets_and_keeps_action_two_unchanged() -> Result<(), String> {
    let handle = install(model(3))?;
    let before = call(handle, 2, "")?;
    let compact = parse(&call(handle, 18, "")?)?;
    assert!(compact["value"]["assets"].is_array());
    assert!(
        query_is_clear(handle)?,
        "compact selection must not leak into the next view"
    );
    assert_eq!(call(handle, 2, "")?, before);
    assert_eq!(
        call(u64::MAX, 18, "")?,
        r#"{"error":"Invalid core handle","inputRejected":false,"runtimeRetired":true}"#
    );
    suwop_drop(handle);
    Ok(())
}

#[test]
fn only_bit_identical_assets_share_an_entry() -> Result<(), String> {
    let handle = install(model(1))?;
    let mut view: suwop_core::app::ViewModel =
        serde_json::from_value(parse(&call(handle, 2, "")?)?["value"].clone())
            .map_err(|e| e.to_string())?;
    suwop_drop(handle);
    let base = asset(0);
    let mut negative_zero = base.clone();
    negative_zero.latitude = Some(-0.0);
    let mut positive_zero = base.clone();
    positive_zero.latitude = Some(0.0);
    let mut nan = base.clone();
    nan.longitude = Some(f64::NAN);
    view.state.snapshots[0].assets = vec![positive_zero, nan.clone()];
    view.photos = vec![suwop_core::domain::UnifiedPhoto {
        assets: vec![negative_zero, nan, base],
        presence: suwop_core::domain::Presence::AppleOnly,
    }];
    let expected = serde_json::to_value(&view).map_err(|e| e.to_string())?;
    let compact = compact::CompactLibrary::new(view);
    // -0.0 and NaN copies are never merged with anything; only `base` is new.
    assert_eq!(compact.assets.len(), 5);
    assert_eq!(compact.snapshot_assets, vec![vec![0, 1]]);
    assert_eq!(compact.photo_assets, vec![vec![2, 3, 4]]);
    let wire = serde_json::to_value(&compact).map_err(|e| e.to_string())?;
    assert_eq!(expand_wire(&wire)?, expected);
    let typed = serde_json::to_value(compact.expand()?).map_err(|e| e.to_string())?;
    assert_eq!(typed, expected);
    Ok(())
}
