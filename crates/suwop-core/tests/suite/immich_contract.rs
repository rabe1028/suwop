use serde_json::{Value, json};
use std::collections::VecDeque;
use suwop_core::{
    app::{CatalogFixture, Effect, Event, ShellOperation, ShellResponse, TestApp, TestLibrary},
    domain::{LibrarySnapshot, Provider, ScanAccess},
    immich::{
        Asset, HttpRequest, HttpResponse, Session, Version, date_string, endpoint, safe_name,
        same_origin, valid_id,
    },
};
const USER: &str = "22222222-2222-4222-8222-222222222222";
const ID: &str = "11111111-1111-4111-8111-111111111111";
const TEST_API_KEY: &str = "fixture-api-key-not-for-debug";

fn debug_session() -> Session {
    Session {
        ordinary_content_guard: None,
        ordinary_content_context: None,
        endpoint: "https://example/api".into(),
        key: TEST_API_KEY.into(),
        user_id: USER.into(),
        scope: "test".into(),
        version: Version {
            major: 3,
            minor: 2,
            patch: 4,
        },
    }
}

#[test]
fn session_debug_redacts_credentials() {
    let session = debug_session();
    let debug = format!("{session:?}");
    assert!(!debug.contains(TEST_API_KEY));
    assert!(debug.contains(USER));
}

#[test]
fn http_request_debug_redacts_credentials() {
    let mut request = debug_session().request("auth/login", "POST", None);
    let bearer = "fixture-bearer-not-for-debug";
    let password = "fixture-password-not-for-debug";
    request
        .headers
        .insert("Authorization".into(), bearer.into());
    request.body = Some(json!({"password": password}));
    let debug = format!("{request:?}");
    assert!(!debug.contains(TEST_API_KEY));
    assert!(!debug.contains("x-api-key"));
    assert!(!debug.contains(bearer));
    assert!(!debug.contains(password));
    assert!(debug.contains("POST"));
}

#[test]
fn configure_event_debug_redacts_credentials() -> Result<(), serde_json::Error> {
    let event: Event = serde_json::from_value(json!({
        "type": "configure",
        "address": "https://example/api",
        "key": TEST_API_KEY,
        "allowHTTP": false,
        "id": "fixture-account",
        "now": 0.0,
    }))?;
    let debug = format!("{event:?}");
    assert!(!debug.contains(TEST_API_KEY));
    assert!(debug.contains("Configure"));
    Ok(())
}

fn asset_json() -> Value {
    json!({"id":ID,"ownerId":USER,"type":"IMAGE","originalFileName":"raw.dng","checksum":"1111111111111111111111111111111111111111","fileCreatedAt":"2026-01-01T00:00:00Z","fileModifiedAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","isFavorite":false,"isOffline":false,"isTrashed":false,"isEdited":false,"libraryId":null})
}

#[test]
fn capture_dates_keep_subseconds_in_both_directions() -> Result<(), String> {
    for date in [1_765_000_000.123_456, 35.999_999_999, -0.25, 10.0] {
        let mut json = asset_json();
        json["fileCreatedAt"] = Value::from(date_string(date));
        let asset: Asset = serde_json::from_value(json).map_err(|e| e.to_string())?;
        let captured = asset
            .record("scope", None, Some(&[]))
            .captured_at
            .ok_or("missing capture date")?;
        assert!((captured - date).abs() < 0.000_001);
    }
    assert_eq!(date_string(f64::NAN), "");
    Ok(())
}

#[test]
fn moving_a_photo_on_the_map_alone_makes_another_revision() -> Result<(), String> {
    let revision = |latitude: Value, longitude: Value| {
        let mut json = asset_json();
        json["exifInfo"] = json!({"latitude": latitude, "longitude": longitude});
        let asset: Asset = serde_json::from_value(json).map_err(|e| e.to_string())?;
        Ok::<_, String>(asset.record("scope", None, Some(&[])).revision)
    };
    let here = revision(json!(35.0), json!(139.0))?;
    assert_eq!(here, revision(json!(35.0), json!(139.0))?);
    for elsewhere in [
        revision(json!(35.000_001), json!(139.0))?,
        revision(json!(35.0), json!(139.000_001))?,
        revision(Value::Null, Value::Null)?,
    ] {
        assert_ne!(here, elsewhere);
    }
    Ok(())
}

fn scan(
    version: Version,
    pages: Vec<Value>,
) -> Result<(Vec<HttpRequest>, suwop_core::app::Inspection), String> {
    let (requests, view, _) = scan_with_peak(version, pages)?;
    Ok((requests, view))
}
fn scan_with_peak(
    version: Version,
    pages: Vec<Value>,
) -> Result<(Vec<HttpRequest>, suwop_core::app::Inspection, usize), String> {
    scan_with_motion(version, pages, None)
}

fn scan_with_motion(
    version: Version,
    pages: Vec<Value>,
    mut motion: Option<Value>,
) -> Result<(Vec<HttpRequest>, suwop_core::app::Inspection, usize), String> {
    let session = Session {
        ordinary_content_guard: None,
        ordinary_content_context: None,
        endpoint: "https://example/api".into(),
        key: "test".into(),
        user_id: USER.into(),
        scope: "test".into(),
        version,
    };
    let core = super::common::seeded_core(
        TestApp,
        TestLibrary {
            state: CatalogFixture {
                schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
                apple_scope: "apple".into(),
                ..CatalogFixture::default()
            },
            model: suwop_core::app::Model {
                session: Some(session),
                ready: true,
                ..suwop_core::app::Model::default()
            },
        },
    );
    let mut pages: VecDeque<_> = pages.into();
    let mut seen = Vec::new();
    let mut effects = core.process_event(Event::Refresh {
        permission: false,
        now: 10.0,
        time_zone: None,
    });
    let mut peak = 0;
    let mut saw_partial = false;
    while !effects.is_empty() {
        peak = peak.max(effects.len());
        let Effect::Io(mut request) = effects.remove(0);
        let value = match &request.operation {
            ShellOperation::AppleScanOpen { scope, .. } => serde_json::to_value(LibrarySnapshot {
                provider: Provider::Apple,
                scope: scope.clone(),
                assets: vec![],
                access: ScanAccess::Full,
                scanned_at: Some(10.0),
            })
            .map_err(|e| e.to_string())?,
            ShellOperation::Http(http) => {
                let body = if http.url.ends_with("search/metadata")
                    || http.url.ends_with("sync/full-sync")
                {
                    pages.pop_front().ok_or("missing response fixture")?
                } else if http
                    .url
                    .ends_with("/assets/00000000-0000-4000-8000-000000000002")
                    && let Some(value) = motion.take()
                {
                    value
                } else {
                    json!([])
                };
                seen.push(http.clone());
                serde_json::to_value(HttpResponse {
                    status: match body.as_str() {
                        Some("forbidden") => 403,
                        Some("partial") => 206,
                        _ => 200,
                    },
                    body,
                    path: None,
                })
                .map_err(|e| e.to_string())?
            }
            _ => return Err("unexpected effect".into()),
        };
        effects.extend(
            core.resolve(
                &mut request,
                ShellResponse {
                    value: Some(value),
                    error: None,
                },
            )
            .map_err(|e| e.to_string())?,
        );
        saw_partial |= assert_partial_preview(&core.view());
    }
    if seen
        .iter()
        .filter(|r| r.url.contains("asset-files?"))
        .count()
        > 32
    {
        assert!(
            saw_partial,
            "must publish before all detail requests resolve"
        );
    }
    Ok((seen, core.view(), peak))
}
fn assert_partial_preview(view: &suwop_core::app::Inspection) -> bool {
    if let Some(snapshot) = view
        .state
        .snapshots
        .iter()
        .find(|s| s.provider == Provider::Immich && s.access == ScanAccess::Limited)
    {
        assert!(
            view.busy,
            "partial publication must not finish the workflow"
        );
        assert!(!snapshot.completely_indexed());
        assert!(!view.can_transfer);
        assert!(!view.photos.is_empty(), "verified subset must be visible");
        assert!(
            view.preview_choices
                .values()
                .any(|choices| !choices.is_empty())
        );
        return true;
    }
    false
}
#[test]
fn endpoint_and_redirect_validation_preserve_proxy_prefix() -> Result<(), String> {
    assert_eq!(
        endpoint("https://example.com/photos/", false)?,
        "https://example.com/photos/api"
    );
    for bad in [
        "http://example.com",
        "https://user:password@example.com",
        "file:///photos",
        "https://example.com/a/../b",
        "https://example.com/%2e%2e",
        "https://example.com?key=test",
    ] {
        assert!(endpoint(bad, false).is_err());
    }
    assert!(endpoint("http://example.com", true).is_ok());
    assert!(same_origin(
        "https://example.com:443/a",
        "https://EXAMPLE.com/b"
    ));
    assert!(!same_origin(
        "https://example.com/a",
        "http://example.com/b"
    ));
    assert!(valid_id("../assets").is_err());
    assert_eq!(safe_name("/a/unsafe\r\n\".jpg"), "unsafe___.jpg");
    Ok(())
}
#[test]
fn v3_cursor_contract_requests_all_stack_members_and_sidecar_inventory() -> Result<(), String> {
    let (seen, view) = scan(
        Version {
            major: 3,
            minor: 2,
            patch: 4,
        },
        vec![
            json!({"assets":{"items":[asset_json()],"nextCursor":"next"}}),
            json!({"assets":{"items":[asset_json()],"nextCursor":null}}),
        ],
    )?;
    assert!(view.error.is_none());
    assert_eq!(view.state.snapshots[1].assets.len(), 1);
    let body = seen[0].body.as_ref().ok_or("missing request body")?;
    assert_eq!(body["withStacked"], true);
    assert_eq!(body["withPeople"], true);
    assert_eq!(
        body["filter"]["visibility"]["in"],
        json!(["timeline", "archive"])
    );
    assert_eq!(
        seen.iter()
            .filter(|r| r.url.ends_with("search/metadata"))
            .nth(1)
            .and_then(|r| r.body.as_ref())
            .ok_or("missing cursor")?["cursor"],
        "next"
    );
    assert!(seen.iter().any(|r| r.url.contains("asset-files?assetId=")));
    Ok(())
}
fn legacy_asset(n: u32, time: &str) -> Value {
    let mut a = asset_json();
    a["id"] = json!(format!("00000000-0000-4000-8000-{n:012}"));
    a["createdAt"] = json!(time);
    a
}

fn legacy_version() -> Version {
    Version {
        major: 2,
        minor: 6,
        patch: 5,
    }
}

#[test]
fn legacy_pagination_covers_ties_in_arbitrary_order_and_resets_for_archive() -> Result<(), String> {
    let first = legacy_asset(1, "1970-01-01T00:00:00.001Z");
    let boundary = "1970-01-01T00:00:00.002Z";
    let mut a = legacy_asset(2, boundary);
    a["exifInfo"] = json!({"dateTimeOriginal":"2000-01-01T00:00:00Z"});
    let mut b = legacy_asset(3, boundary);
    b["fileCreatedAt"] = json!("2024-01-01T00:00:00Z");
    let mut hidden = legacy_asset(4, boundary);
    hidden["visibility"] = json!("locked");
    let mut archived = legacy_asset(5, "2020-01-01T00:00:00Z");
    archived["visibility"] = json!("archive");
    let (seen, view) = scan(
        legacy_version(),
        vec![
            json!({"assets":{"items":[hidden,first,b],"nextPage":"2"}}),
            json!({"assets":{"items":[b,hidden,a],"nextPage":null}}),
            json!({"assets":{"items":[a,hidden,b,first],"nextPage":null}}),
            json!({"assets":{"items":[archived],"nextPage":null}}),
        ],
    )?;
    assert!(view.error.is_none(), "{:?}", view.error);
    let requests: Vec<_> = seen
        .iter()
        .filter(|r| r.url.ends_with("search/metadata"))
        .filter_map(|r| r.body.as_ref())
        .collect();
    assert_eq!(requests.len(), 4);
    assert!(
        requests
            .iter()
            .all(|r| r["page"] == 1 && r["order"] == "desc")
    );
    assert_eq!(requests[0]["visibility"], "timeline");
    assert_eq!(requests[1]["createdAfter"], boundary);
    assert_eq!(requests[1]["createdBefore"], requests[0]["createdBefore"]);
    assert_eq!(requests[2]["createdBefore"], boundary);
    assert!(requests[2].get("createdAfter").is_none());
    assert_eq!(requests[3]["visibility"], "archive");
    assert!(requests[3].get("createdAfter").is_none());
    assert_eq!(requests[3]["createdBefore"], requests[0]["createdBefore"]);
    let remote = view
        .state
        .snapshots
        .iter()
        .find(|s| s.provider == Provider::Immich)
        .ok_or("missing inventory")?;
    assert_eq!(remote.access, ScanAccess::Full);
    assert_eq!(remote.assets.len(), 4);
    for n in [1, 2, 3, 5] {
        assert!(
            remote
                .assets
                .iter()
                .any(|x| x.key.asset_id == legacy_asset(n, boundary)["id"])
        );
    }
    Ok(())
}

#[test]
fn legacy_pagination_refuses_unprovable_pages() -> Result<(), String> {
    let a = legacy_asset(1, "2026-01-01T00:00:00Z");
    let b = legacy_asset(2, "2026-01-02T00:00:00Z");
    for pages in [
        vec![json!({"assets":{"items":[],"nextPage":"2"}})],
        vec![json!({"assets":{"items":[asset_json()],"nextPage":"2"}})],
        vec![json!({"assets":{"items":[a,b],"nextPage":"3"}})],
        vec![
            json!({"assets":{"items":[a,b],"nextPage":"2"}}),
            json!({"assets":{"items":[a],"nextPage":null}}),
        ],
        vec![
            json!({"assets":{"items":[a,b],"nextPage":"2"}}),
            json!({"assets":{"items":[b],"nextPage":null}}),
            json!({"assets":{"items":[legacy_asset(4,"2026-02-01T00:00:00Z")],"nextPage":null}}),
        ],
        vec![json!({"assets":{"items":[a,a],"nextPage":null}})],
    ] {
        let (_, v) = scan(legacy_version(), pages)?;
        assert!(v.error.is_some());
        assert!(
            !v.state
                .snapshots
                .iter()
                .any(|s| s.provider == Provider::Immich && s.access == ScanAccess::Full)
        );
    }
    Ok(())
}
#[test]
fn missing_or_repeated_page_tokens_never_prove_complete_inventory() -> Result<(), String> {
    for pages in [
        vec![json!({"assets":{"items":[]}})],
        vec![
            json!({"assets":{"items":[],"nextCursor":"again"}}),
            json!({"assets":{"items":[],"nextCursor":"again"}}),
        ],
    ] {
        let (_, view) = scan(
            Version {
                major: 3,
                minor: 2,
                patch: 4,
            },
            pages,
        )?;
        assert!(view.error.is_some());
        assert!(
            !view
                .state
                .snapshots
                .iter()
                .any(|s| s.provider == Provider::Immich && s.completely_indexed())
        );
    }
    Ok(())
}
#[test]
fn external_unknown_sidecar_and_missing_live_companion_are_copy_only()
-> Result<(), Box<dyn std::error::Error>> {
    let asset: Asset = serde_json::from_value(asset_json())?;
    assert_ne!(
        asset.record("scope", None, None).deletion_blockers,
        [] as [String; 0]
    );
    assert_eq!(
        asset.record("scope", None, Some(&[])).deletion_blockers,
        [] as [String; 0]
    );
    let mut native = asset_json();
    native["libraryId"] = json!(ID);
    let asset: Asset = serde_json::from_value(native)?;
    assert_ne!(
        asset.record("scope", None, Some(&[])).deletion_blockers,
        [] as [String; 0]
    );
    let mut native = asset_json();
    native["livePhotoVideoId"] = json!(ID);
    let asset: Asset = serde_json::from_value(native)?;
    assert!(!asset.record("scope", None, Some(&[])).inventory_complete);
    Ok(())
}

#[test]
fn unexpected_locked_search_members_are_excluded_without_losing_timeline_or_archive()
-> Result<(), String> {
    let mut ordinary = asset_json();
    ordinary["visibility"] = json!("timeline");
    let mut archived = asset_json();
    archived["id"] = json!("33333333-3333-4333-8333-333333333333");
    archived["visibility"] = json!("archive");
    let mut locked = asset_json();
    locked["id"] = json!("44444444-4444-4444-8444-444444444444");
    locked["visibility"] = json!("locked");
    locked["originalFileName"] = json!("PRIVATE-LOCKED.jpg");
    let (_, view) = scan(
        Version {
            major: 3,
            minor: 2,
            patch: 4,
        },
        vec![json!({"assets":{"items":[ordinary,archived,locked],"nextCursor":null}})],
    )?;
    let snapshot = view
        .state
        .snapshots
        .iter()
        .find(|s| s.provider == Provider::Immich)
        .ok_or("missing remote snapshot")?;
    assert_eq!(snapshot.assets.len(), 2);
    assert!(snapshot.assets.iter().any(|a| a.key.asset_id == ID));
    assert!(
        snapshot
            .assets
            .iter()
            .any(|a| a.key.asset_id == "33333333-3333-4333-8333-333333333333")
    );
    assert!(
        !serde_json::to_string(&view)
            .map_err(|e| e.to_string())?
            .contains("PRIVATE-LOCKED")
    );
    Ok(())
}

#[test]
fn hydration_is_bounded_parallel_and_publishes_every_asset() -> Result<(), String> {
    let items: Vec<_> = (1..=65)
        .map(|n| {
            let mut item = asset_json();
            item["id"] = json!(format!("{n:08}-1111-4111-8111-111111111111"));
            item
        })
        .collect();
    let (seen, view, peak) = scan_with_peak(
        Version {
            major: 3,
            minor: 2,
            patch: 4,
        },
        vec![json!({"assets":{"items":items,"nextCursor":null}})],
    )?;
    assert_eq!(peak, 32, "requests must overlap without unbounded fan-out");
    assert!(view.error.is_none(), "{:?}", view.error);
    assert!(!view.busy);
    assert_eq!(view.state.snapshots[1].assets.len(), 65);
    assert_eq!(
        seen.iter()
            .filter(|r| r.url.contains("asset-files?"))
            .count(),
        65
    );
    assert!(!view.status.contains("取得中"));
    Ok(())
}

#[test]
fn legacy_pagination_widens_one_tie_and_fails_closed_at_the_server_limit() -> Result<(), String> {
    let time = "2026-01-01T00:00:00Z";
    let same: Vec<_> = (0..1000)
        .map(|n| {
            let mut a = legacy_asset(n, time);
            // The boundary precedes owner filtering. Avoid unrelated detail requests.
            a["ownerId"] = json!("another");
            a
        })
        .collect();
    let mut replay: Vec<_> = same[..501].iter().rev().cloned().collect();
    replay.push(legacy_asset(1001, "2026-01-02T00:00:00Z"));
    let first = json!({"assets":{"items":same[..500],"nextPage":"2"}});
    let (seen, view) = scan(
        legacy_version(),
        vec![
            first.clone(),
            json!({"assets":{"items":replay,"nextPage":null}}),
            json!({"assets":{"items":[],"nextPage":null}}),
        ],
    )?;
    assert!(view.error.is_none());
    let requests: Vec<_> = seen
        .iter()
        .filter(|r| r.url.ends_with("search/metadata"))
        .filter_map(|r| r.body.as_ref())
        .collect();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0]["size"], 500);
    assert_eq!(requests[1]["size"], 1000);
    assert_eq!(requests[1]["page"], 1);
    assert_eq!(requests[2]["size"], 500);
    for second in [
        json!({"assets":{"items":same,"nextPage":"2"}}),
        json!({"assets":{"items":same,"nextPage":"3"}}),
    ] {
        let (_, failed) = scan(legacy_version(), vec![first.clone(), second])?;
        assert!(failed.error.is_some());
        assert!(
            !failed
                .state
                .snapshots
                .iter()
                .any(|s| s.provider == Provider::Immich && s.access == ScanAccess::Full)
        );
    }
    Ok(())
}
fn mobile_version() -> Version {
    Version {
        major: 2,
        minor: 7,
        patch: 5,
    }
}

fn mobile_asset(n: u32) -> Value {
    let mut a = legacy_asset(n, "1970-01-01T00:00:01Z");
    a["visibility"] = json!("timeline");
    a["stack"] = Value::Null;
    a
}

#[test]
fn mobile_sync_resolves_only_the_linked_hidden_live_video_without_publishing_it()
-> Result<(), String> {
    let mut parent = mobile_asset(1);
    let mut motion = mobile_asset(2);
    parent["livePhotoVideoId"] = motion["id"].clone();
    motion["type"] = json!("VIDEO");
    motion["visibility"] = json!("hidden");
    motion["originalFileName"] = json!("paired.mov");
    for (field, value, valid) in [
        ("visibility", json!("hidden"), true),
        ("visibility", json!("locked"), false),
        ("ownerId", json!("other"), false),
        ("id", mobile_asset(3)["id"].clone(), false),
        ("isTrashed", json!(true), false),
        ("type", json!("IMAGE"), false),
        ("isOffline", json!(true), false),
        ("checksum", json!("bad"), false),
    ] {
        let mut reply = motion.clone();
        reply[field] = value;
        let (seen, view, _) = scan_with_motion(
            mobile_version(),
            vec![json!([parent]), json!([])],
            Some(reply),
        )?;
        assert!(view.error.is_none(), "{field}: {:?}", view.error);
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[1].method, "GET");
        assert!(
            seen[1]
                .url
                .ends_with("/assets/00000000-0000-4000-8000-000000000002")
        );
        let assets = &view
            .state
            .snapshots
            .iter()
            .find(|s| s.provider == Provider::Immich)
            .ok_or("missing scan")?
            .assets;
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].key.asset_id, parent["id"]);
        assert_eq!(assets[0].inventory_complete, valid, "{field}");
        assert_eq!(assets[0].resources[1].sha1.is_some(), valid, "{field}");
    }
    Ok(())
}

#[test]
fn mobile_sync_uses_the_last_raw_id_and_does_not_fetch_individual_stacks() -> Result<(), String> {
    let mut first: Vec<_> = (1..=500).map(mobile_asset).collect();
    let stack = json!({"id": ID, "primaryAssetId":first[0]["id"],"assetCount":2});
    first[0]["stack"] = stack.clone();
    first[1]["stack"] = stack;
    first[2]["visibility"] = json!("hidden");
    first[3]["isTrashed"] = json!(true);
    first[4]["createdAt"] = json!("1970-01-01T00:00:12Z");
    first[499]["visibility"] = json!("locked");
    let cursor = first[499]["id"].clone();
    let mut archived = mobile_asset(501);
    archived["visibility"] = json!("archive");
    let (seen, view) = scan(
        mobile_version(),
        vec![
            Value::String(json!(first).to_string()),
            json!([archived]),
            json!([]),
        ],
    )?;
    assert!(view.error.is_none(), "{:?}", view.error);
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|r| r.url.ends_with("/sync/full-sync")
        && r.method == "POST"
        && r.json_text_response == Some(true)));
    let request = seen[0].body.as_ref().ok_or("missing request")?;
    assert_eq!(request["limit"], 500);
    assert!(request.get("lastId").is_none());
    assert_eq!(
        seen[1].body.as_ref().ok_or("missing request")?["lastId"],
        cursor
    );
    assert_eq!(
        seen[2].body.as_ref().ok_or("missing request")?["lastId"],
        archived["id"]
    );
    let assets = &view
        .state
        .snapshots
        .iter()
        .find(|s| s.provider == Provider::Immich && s.access == ScanAccess::Full)
        .ok_or("missing Immich scan")?
        .assets;
    assert_eq!(assets.len(), 497);
    assert_eq!(
        assets
            .iter()
            .filter(|a| a.immich_stack_membership.is_some())
            .count(),
        2
    );
    assert!(assets.iter().any(|a| archived["id"] == a.key.asset_id));
    Ok(())
}

#[test]
fn mobile_sync_falls_back_only_before_the_first_page() -> Result<(), String> {
    let mut a = mobile_asset(1);
    let empty = json!({"assets":{"items":[],"nextPage":null}});
    let (requests, result) = scan(
        mobile_version(),
        vec![
            json!("forbidden"),
            json!({"assets":{"items":[a],"nextPage":null}}),
            empty,
        ],
    )?;
    assert!(result.error.is_none());
    assert_eq!(requests.len(), 3);
    assert!(requests[0].url.ends_with("sync/full-sync"));
    for (request, view) in requests[1..].iter().zip(["timeline", "archive"]) {
        assert!(request.url.ends_with("search/metadata"));
        assert_eq!(request.json_text_response, None);
        assert_eq!(
            request.body.as_ref().ok_or("no filter")?["visibility"],
            view
        );
    }
    a["visibility"] = json!("locked");
    let page: Vec<_> = (1..=500)
        .map(|id| {
            let mut x = mobile_asset(id);
            x["visibility"] = json!("locked");
            x
        })
        .collect();
    for invalid in [
        json!("forbidden"),
        json!("partial"),
        json!([a]),
        json!("["),
        json!({"error":"not an array"}),
    ] {
        let (requests, result) = scan(mobile_version(), vec![json!(page), invalid])?;
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|r| r.url.ends_with("sync/full-sync")));
        assert!(result.error.is_some());
        assert!(
            !result
                .state
                .snapshots
                .iter()
                .any(|s| s.provider == Provider::Immich && s.access == ScanAccess::Full)
        );
    }
    Ok(())
}

#[test]
fn mobile_sync_rejects_invalid_pages_without_completing_the_scan() -> Result<(), String> {
    let mut wrong_owner = mobile_asset(1);
    wrong_owner["ownerId"] = json!(ID);
    let mut unknown = mobile_asset(1);
    unknown["visibility"] = Value::Null;
    let mut invalid_id = mobile_asset(1);
    invalid_id["id"] = json!("not a uuid");
    let mut invalid_date = mobile_asset(1);
    invalid_date["createdAt"] = Value::Null;
    let oversized: Vec<_> = (1..=501).map(mobile_asset).collect();
    for rows in [
        json!([wrong_owner]),
        json!([unknown]),
        json!([invalid_id]),
        json!([invalid_date]),
        json!([mobile_asset(1), mobile_asset(1)]),
        json!([mobile_asset(2), mobile_asset(1)]),
        json!(oversized),
    ] {
        let (requests, result) = scan(mobile_version(), vec![rows])?;
        assert_eq!(requests.len(), 1);
        assert!(result.error.is_some());
        assert!(
            !result
                .state
                .snapshots
                .iter()
                .any(|s| s.provider == Provider::Immich && s.access == ScanAccess::Full)
        );
    }
    Ok(())
}
