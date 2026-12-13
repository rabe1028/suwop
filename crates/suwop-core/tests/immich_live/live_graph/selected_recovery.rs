//! Seeded legacy recovery on a real server, not a native-metadata causation test.
use super::*;
use crux_core::Core;
use suwop_core::{
    app::{ConnectionSettings, TestApp, TestLibrary},
    domain::{AssetKey, Provider},
    immich_locked::Secret,
    immich_visibility::{ImmichVisibility, ImmichVisibilityUnsupportedReason},
};
#[path = "selected_recovery_fixture.rs"]
mod fixture;
#[path = "selected_recovery_shell.rs"]
mod shell;
pub(super) use fixture::Fixture;
use shell::RecoveryShell;
const SCENE: &str = "11111111-1111-4111-8111-111111111111";
const GRANT: &str = "22222222-2222-4222-8222-222222222222";
const OP: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

#[test]
#[ignore = "requires the isolated Docker Immich harness"]
fn real_legacy_image_inspect_records_linked_selected_state_without_replay() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("suwop-selected-recovery-{}", std::process::id()));
    std::fs::create_dir_all(&root).map_err(|_| "recovery directory")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let fixture = Fixture::setup(&agent, &root)?;
    let baseline = fixture.observe(&agent, &root)?;
    evidence("observer-before", &baseline)?;
    for outcome in ["applied", "unknown"] {
        exercise(&agent, &fixture, outcome)?;
        let after = fixture.observe(&agent, &root)?;
        assert_eq!(after, baseline);
        evidence(&format!("observer-after-{outcome}"), &after)?;
    }
    fixture.close(&agent)?;
    std::fs::remove_dir_all(root).map_err(|_| "recovery cleanup")?;
    Ok(())
}
pub(super) fn seeded_history(session: &Session, input: &Value) -> Result<crate::LiveCore, String> {
    let mut state = suwop_core::app::CatalogFixture::decode_archive(input.clone())?;
    assert_eq!(state.schema_version, 12);
    let settings = ConnectionSettings {
        address: session.endpoint.clone(),
        allow_http: true,
        credential_id: "fixture".into(),
    };
    state.connection = Some(settings.clone());
    state
        .immich_connections
        .push(suwop_core::connections::ImmichConnection {
            scope: session.scope.clone(),
            settings,
            version: session.version.clone(),
        });
    let core = crate::seeded_core(TestLibrary {
        state,
        model: suwop_core::app::Model {
            session: Some(session.clone()),
            ..Default::default()
        },
    });
    assert_eq!(
        core.journal.raw()?["immichVisibilityOperations"],
        input["immichVisibilityOperations"]
    );
    Ok(core)
}
fn legacy_witness(key: &AssetKey) -> Result<String, String> {
    let bytes = serde_json::to_vec(&(key, "IMAGE", fixture::STILL_SHA1, "unlinked", "unstacked"))
        .map_err(|_| "legacy witness encode")?;
    Ok(format!("{:x}", sha2::Sha256::digest(bytes)))
}
#[test]
fn seeded_image_witness_matches_retained_schema_seven_codec() -> Result<(), String> {
    let key = AssetKey {
        provider: Provider::Immich,
        scope: "http://127.0.0.1:22875/api#7c8f099a-a489-4872-92a6-a2fee56a6a9e".into(),
        asset_id: "59e552ca-12c2-44a3-b47d-16372fc06cc2".into(),
    };
    assert_eq!(
        legacy_witness(&key)?,
        "9c478763f2b84ae21f3592c1943903999b57bfe4d9aa4cb9340785a869df6285"
    );
    Ok(())
}
#[test]
fn selected_history_survives_initialization_without_replay() -> Result<(), String> {
    let endpoint = "http://127.0.0.1:22875/api";
    let owner = "7c8f099a-a489-4872-92a6-a2fee56a6a9e";
    let session = Session {
        ordinary_content_guard: None,
        ordinary_content_context: None,
        endpoint: endpoint.into(),
        key: "fixture".into(),
        user_id: owner.into(),
        scope: format!("{endpoint}#{owner}"),
        version: immich::Version {
            major: 3,
            minor: 3,
            patch: 3,
        },
    };
    let key = AssetKey {
        provider: Provider::Immich,
        scope: session.scope.clone(),
        asset_id: "59e552ca-12c2-44a3-b47d-16372fc06cc2".into(),
    };
    for outcome in ["applied", "unknown"] {
        let input = legacy(&key, &session, outcome)?;
        let core = seeded_history(&session, &input)?;
        for current in [&core, &core.journal.restart(&session, false)] {
            assert!(
                current
                    .process_event(Event::Initialize {
                        scope: "apple".into()
                    })
                    .is_empty()
            );
            assert!(current.view().error.is_none());
            let state = current.journal.read()?;
            assert!(suwop_core::immich_visibility::fences(&state, &key));
            assert_eq!(
                json!(state.immich_visibility_operations),
                input["immichVisibilityOperations"]
            );
            assert_eq!(current.journal.commits(), 0);
        }
    }
    Ok(())
}
fn evidence(label: &str, value: &Value) -> Result<(), String> {
    use std::io::Write;
    let root = std::path::PathBuf::from(
        std::env::var_os("SUWOP_NATIVE_LIVE_EVIDENCE_DIR").ok_or("recovery evidence root")?,
    )
    .join("selected-recovery");
    std::fs::create_dir_all(&root).map_err(|_| "recovery evidence directory")?;
    let encoded = serde_json::to_vec_pretty(value).map_err(|_| "recovery evidence encode")?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(format!("{label}.json")))
        .and_then(|mut f| f.write_all(&encoded))
        .map_err(|_| "recovery evidence write".into())
}
pub(super) fn legacy(key: &AssetKey, session: &Session, outcome: &str) -> Result<Value, String> {
    // Frozen schema-7 IMAGE identity codec; no current relationship authority is invented.
    let witness = legacy_witness(key)?;
    let operation = json!({"kind":"lockedTransition","id":OP,"scope":key.scope,"key":key,
        "witnessDigest":witness,"from":"timeline","to":"locked","outcome":outcome,
        "observation":if outcome == "applied" {json!("locked")} else {Value::Null},
        "albumMembershipObservation":if outcome == "applied" {"noAccessibleMemberships"} else {"notChecked"}});
    let state = CatalogFixture {
        schema_version: 7,
        apple_scope: "apple".into(),
        connection: Some(ConnectionSettings {
            address: session.endpoint.clone(),
            allow_http: true,
            credential_id: "fixture".into(),
        }),
        ..CatalogFixture::default()
    };
    let mut raw = serde_json::to_value(state).map_err(|_| "legacy state encode")?;
    // Strip journals introduced after schema 7. A historical file never
    // contained them; migration intentionally rejects newer authority disguised as old.
    let object = raw.as_object_mut().ok_or("legacy state object")?;
    for field in [
        "immichLiveOperations",
        "immichLiveUnstartedClosures",
        "metadataOperations",
        "externalImports",
    ] {
        object.remove(field).ok_or("legacy fixture field shape")?;
    }
    raw["immichVisibilityOperations"] = json!([operation]);
    Ok(raw)
}
fn open(email: &str, grant: &str) -> Event {
    Event::OpenImmichLocked {
        scene_id: SCENE.into(),
        request_id: grant.into(),
        email: Secret(email.into()),
        password: Secret("GraphFixtureOnly123!".into()),
        pin_code: Secret(super::PIN.into()),
    }
}
fn inspect(grant: &str) -> Event {
    Event::InspectImmichVisibility {
        record_id: OP.into(),
        grant_id: grant.into(),
        scene_id: SCENE.into(),
    }
}
fn old_fields(mut operation: Value) -> Value {
    operation
        .as_object_mut()
        .map(|o| o.remove("selectedObservation"));
    operation
}
fn exercise(agent: &ureq::Agent, fixture: &Fixture, outcome: &str) -> Result<(), String> {
    let key = fixture.key();
    let input = legacy(&key, &fixture.elevated.ordinary, outcome)?;
    let old = input["immichVisibilityOperations"][0].clone();
    evidence(&format!("{outcome}-legacy-input"), &input)?;
    let core = seeded_history(&fixture.elevated.ordinary, &input)?;
    let mut host = RecoveryShell::new(agent, &fixture.elevated.ordinary, core.journal.clone());
    host.run(
        &core,
        Event::Initialize {
            scope: "apple".into(),
        },
    )?;
    assert_eq!(host.operation()?, old);
    evidence(&format!("{outcome}-migrated-before"), &host.raw()?)?;
    host.authenticate(&core, &fixture.email, GRANT)?;
    if outcome == "unknown" {
        assert_no_selected_row(&core, &key);
    }
    host.reset_trace();
    host.inspect_only = Some(key.asset_id.clone());
    let commits = host.journal.commits();
    host.run(&core, inspect(GRANT))?;
    host.assert_inspect_trace();
    assert_eq!(host.journal.commits(), commits + 1);
    let observed = host.operation()?;
    evidence(&format!("{outcome}-after-inspect"), &host.raw()?)?;
    evidence(&format!("{outcome}-inspect-effects"), &json!(host.trace))?;
    assert_eq!(old_fields(observed.clone()), old);
    let proof = &observed["selectedObservation"];
    assert_eq!(proof["visibility"], "locked");
    assert_eq!(proof["configuration"], "linked");
    for field in ["selectedIdentityDigest", "configurationDigest"] {
        let digest = proof[field].as_str().ok_or("observation digest")?;
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|c| c.is_ascii_hexdigit()));
    }
    assert_ne!(proof["selectedIdentityDigest"], observed["witnessDigest"]);
    assert_projection(&core, &key, &fixture.motion, outcome)?;
    assert_fenced(&core, &host, &key)?;
    host.reset_trace();
    host.run(
        &core,
        Event::PrepareImmichVisibility {
            key: key.clone(),
            to: ImmichVisibility::Archive,
            operation_id: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".into(),
            grant_id: GRANT.into(),
            scene_id: SCENE.into(),
        },
    )?;
    assert_eq!(host.trace, [] as [String; 0]);
    assert_eq!(host.operation()?, observed);
    host.inspect_only = None;
    host.run(&core, Event::CloseImmichLocked)?;
    reload(&mut host, fixture, outcome, &key, &old, &observed)
}
fn assert_projection(
    core: &Core<TestApp>,
    key: &AssetKey,
    motion: &str,
    outcome: &str,
) -> Result<(), String> {
    let view = core.view();
    let entries = view
        .immich_locked_view
        .entries
        .ok_or("authenticated rows")?;
    let row = entries
        .iter()
        .find(|e| e.asset.key == *key)
        .ok_or("fresh selected row")?;
    let hint = &row.visibility_action;
    assert!(!hint.can_lock && !hint.can_show_timeline && !hint.can_show_archive);
    assert_eq!(hint.reason, Some(ImmichVisibilityUnsupportedReason::Live));
    let history = view
        .immich_visibility_view
        .history
        .ok_or("authenticated history")?;
    let summary = history
        .iter()
        .find(|r| r.record_id == OP)
        .ok_or("selected summary")?;
    let raw = serde_json::to_value(summary).map_err(|_| "summary encode")?;
    assert_eq!(
        raw["selectedObservation"],
        json!({"visibility":"locked","configuration":"linked"})
    );
    assert_eq!(raw["outcome"], outcome);
    assert_eq!(
        raw["observation"],
        if outcome == "applied" {
            json!("locked")
        } else {
            Value::Null
        }
    );
    let text = raw.to_string();
    assert!(!text.contains(motion) && !text.contains("Digest"));
    assert!(view.immich_locked_view.image.is_none());
    Ok(())
}
fn assert_no_selected_row(core: &Core<TestApp>, key: &AssetKey) {
    assert!(
        core.view()
            .immich_locked_view
            .entries
            .unwrap_or_default()
            .iter()
            .all(|e| e.asset.key != *key)
    );
}
fn assert_fenced(
    core: &Core<TestApp>,
    host: &RecoveryShell<'_>,
    key: &AssetKey,
) -> Result<(), String> {
    let state = host.journal.read()?;
    assert!(suwop_core::immich_visibility::fences(&state, key));
    assert!(!core.view().ordinary_content_keys.contains(key));
    Ok(())
}
fn reload(
    host: &mut RecoveryShell<'_>,
    fixture: &Fixture,
    outcome: &str,
    key: &AssetKey,
    old: &Value,
    observed: &Value,
) -> Result<(), String> {
    let core = host.journal.restart(&fixture.elevated.ordinary, false);
    host.reset_trace();
    host.run(
        &core,
        Event::Initialize {
            scope: "apple".into(),
        },
    )?;
    assert_eq!(host.trace, [] as [String; 0]);
    assert_eq!(&host.operation()?, observed);
    evidence(&format!("{outcome}-durable-reload"), &host.raw()?)?;
    assert_eq!(&old_fields(host.operation()?), old);
    assert_fenced(&core, host, key)?;
    let view = core.view();
    assert!(view.immich_locked_view.grant_id.is_none());
    assert!(view.immich_locked_view.entries.is_none() && view.immich_locked_view.image.is_none());
    assert!(view.immich_visibility_view.history.is_none());
    host.reset_trace();
    host.run(&core, inspect(GRANT))?;
    assert_eq!(host.trace, [] as [String; 0]);
    if outcome == "unknown" {
        let next = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
        host.authenticate(&core, &fixture.email, next)?;
        assert_no_selected_row(&core, key);
        host.reset_trace();
        host.inspect_only = Some(key.asset_id.clone());
        host.run(&core, inspect(next))?;
        host.assert_inspect_trace();
        assert_projection(&core, key, &fixture.motion, outcome)?;
        assert_eq!(&host.operation()?, observed);
        host.inspect_only = None;
        host.run(&core, Event::CloseImmichLocked)?;
    }
    Ok(())
}

#[path = "live_resource_plan.rs"]
mod live_resource_plan;
