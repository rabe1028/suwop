use super::common::TestCore;
use super::common::{ID, SHA, asset as fixture_asset, snapshot};
use serde_json::{Value, json};
use suwop_core::{
    app::{CatalogFixture, Effect, Event, ShellOperation, ShellResponse, TestApp, TestLibrary},
    domain::{
        FileSignature, LibrarySnapshot, Provider, ScanAccess, StoredAsset, TransferBundle,
        TransferFile, TransferIntent, TransferPhase, TransferReceipt, verify_source,
    },
    immich::{HttpResponse, Session, Version},
    trash::{AppleTrashOperation, AppleTrashOutcome},
};

const OWNER: &str = "22222222-2222-4222-8222-222222222222";

fn asset(provider: Provider) -> StoredAsset {
    fixture_asset(provider, false)
}
fn state() -> CatalogFixture {
    CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        snapshots: [Provider::Apple, Provider::Immich]
            .into_iter()
            .map(|provider| snapshot(asset(provider), ScanAccess::Full))
            .collect(),
        ..CatalogFixture::default()
    }
}
fn core(state: CatalogFixture) -> TestCore {
    super::common::seeded_test_core(
        TestApp,
        TestLibrary {
            state,
            model: suwop_core::app::Model {
                session: Some(Session {
                    ordinary_content_guard: None,
                    ordinary_content_context: None,
                    endpoint: "https://test/api".into(),
                    key: "test".into(),
                    user_id: OWNER.into(),
                    scope: "remote".into(),
                    version: Version {
                        major: 3,
                        minor: 2,
                        patch: 4,
                    },
                }),
                ready: true,
                ..suwop_core::app::Model::default()
            },
        },
    )
}

#[derive(Clone, Copy)]
enum Fault {
    None,
    FavoriteOnly,
    Duplicate,
    Missing,
    WrongKey,
    WrongValue,
    LostNativeResponse,
    ChangedInventory,
    LostRemoteResponse,
}
struct Native {
    apple: StoredAsset,
    remote_favorite: bool,
    fault: Fault,
    apple_writes: usize,
    remote_writes: usize,
}
impl Native {
    fn new(fault: Fault) -> Self {
        Self {
            apple: asset(Provider::Apple),
            remote_favorite: false,
            fault,
            apple_writes: 0,
            remote_writes: 0,
        }
    }
    fn remote_asset(&self) -> Value {
        json!({
            "id":ID,"ownerId":OWNER,"type":"IMAGE","originalFileName":"photo.jpg",
            "checksum":SHA,"fileCreatedAt":"1970-01-01T00:00:10Z",
            "fileModifiedAt":"1970-01-01T00:00:10Z","updatedAt":"1970-01-01T00:00:10Z",
            "isFavorite":self.remote_favorite,"isOffline":false,"isTrashed":false,
            "isEdited":false,"isExternal":false,
            "exifInfo":{"fileSizeInByte":12,"latitude":1.0,"longitude":2.0}
        })
    }
    fn handle(&mut self, operation: ShellOperation) -> Result<Value, String> {
        match operation {
            ShellOperation::AppleFavorite { expected, value } => {
                suwop_core::apple_write::AppleWriteCheck::Favorite {
                    expected,
                    observed: vec![self.apple.clone()],
                }
                .validate()?;
                self.apple_writes += 1;
                self.apple.is_favorite = value;
                if matches!(self.fault, Fault::FavoriteOnly) {
                    return serde_json::to_value([self.apple.clone()]).map_err(|e| e.to_string());
                }
                self.apple.revision = "after".into();
                self.apple.modified_at = Some(20.0);
                for resource in &mut self.apple.resources {
                    resource.sha1 = None;
                    resource.bytes = None;
                }
                let mut returned = vec![self.apple.clone()];
                match self.fault {
                    Fault::Duplicate => returned.push(self.apple.clone()),
                    Fault::Missing => returned.clear(),
                    Fault::WrongKey => returned[0].key.scope = "other".into(),
                    Fault::WrongValue => returned[0].is_favorite = !value,
                    Fault::LostNativeResponse => return Err("lost native response".into()),
                    Fault::ChangedInventory => returned[0].resources[0].name = "changed.jpg".into(),
                    Fault::None | Fault::FavoriteOnly | Fault::LostRemoteResponse => {}
                }
                serde_json::to_value(returned).map_err(|e| e.to_string())
            }
            ShellOperation::AppleScanOpen { scope, .. } => serde_json::to_value(LibrarySnapshot {
                provider: Provider::Apple,
                scope,
                assets: vec![self.apple.clone()],
                access: ScanAccess::Full,
                scanned_at: Some(20.0),
            })
            .map_err(|e| e.to_string()),
            ShellOperation::Http(request) => {
                let body = if request.method == "PUT" {
                    self.remote_writes += 1;
                    self.remote_favorite = request
                        .body
                        .as_ref()
                        .and_then(|b| b["isFavorite"].as_bool())
                        .ok_or("missing favorite")?;
                    if matches!(self.fault, Fault::LostRemoteResponse) {
                        return Err("lost remote response".into());
                    }
                    Value::Null
                } else if request.url.ends_with("/search/metadata") {
                    json!({"assets":{"items":[self.remote_asset()],"nextCursor":null}})
                } else if request.url.contains("asset-files") {
                    json!([])
                } else {
                    self.remote_asset()
                };
                serde_json::to_value(HttpResponse {
                    status: 200,
                    body,
                    path: None,
                })
                .map_err(|e| e.to_string())
            }
            _ => Err("unexpected effect".into()),
        }
    }
    fn run(&mut self, core: &TestCore, event: Event) -> Result<(), String> {
        let mut effects = core.process_event(event);
        let mut steps = 0;
        while !effects.is_empty() {
            steps += 1;
            if steps > 100 {
                return Err("effect loop did not terminate".into());
            }
            let Effect::Io(mut request) = effects.remove(0);
            let response = match self.handle(request.operation.clone()) {
                Ok(value) => ShellResponse {
                    value: Some(value),
                    error: None,
                },
                Err(error) => ShellResponse {
                    value: None,
                    error: Some(error.into()),
                },
            };
            effects.extend(
                core.resolve(&mut request, response)
                    .map_err(|e| e.to_string())?,
            );
        }
        assert!(!core.view().busy);
        Ok(())
    }
}
fn favorite_event(providers: &[Provider]) -> Event {
    Event::SetFavorite {
        keys: providers.iter().map(|p| asset(*p).key).collect(),
        value: true,
        expected_apple: providers
            .iter()
            .filter(|&&p| p == Provider::Apple)
            .map(|&p| (&asset(p)).into())
            .collect(),
    }
}

#[test]
fn favorite_and_normal_refresh_keep_unified_originals_and_the_fresh_revision() -> Result<(), String>
{
    let core = core(state());
    let mut native = Native::new(Fault::None);
    assert_eq!(core.view().photos.len(), 1);
    native.run(&core, favorite_event(&[Provider::Apple]))?;
    let changed = core.view();
    assert!(changed.error.is_none());
    assert_eq!(changed.photos.len(), 1);
    assert_eq!(changed.photos[0].assets.len(), 2);
    let fresh = &changed.state.snapshots[0].assets[0];
    assert!(fresh.is_favorite);
    assert!(fresh.fingerprints_complete());
    assert_eq!(fresh.resources[0].bytes, Some(12));
    assert_eq!(fresh.revision, "after");
    assert_eq!(fresh.modified_at, Some(20.0));
    assert_eq!(fresh.captured_at, Some(10.0));
    assert_eq!((fresh.latitude, fresh.longitude), (Some(1.0), Some(2.0)));
    let saved = core
        .catalog
        .read(|tx| tx.asset(&fresh.key))
        .map_err(|e| e.to_string())?;
    assert_eq!(saved.as_ref(), Some(fresh));
    assert_eq!(
        changed.state.receipts,
        [] as [suwop_core::domain::TransferReceipt; 0]
    );
    native.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 20.0,
            time_zone: None,
        },
    )?;
    let refreshed = core.view();
    assert!(refreshed.error.is_none());
    assert_eq!(refreshed.photos.len(), 1);
    assert_eq!(refreshed.photos[0].assets.len(), 2);
    assert!(refreshed.state.snapshots[0].assets[0].fingerprints_complete());
    assert_eq!(native.apple_writes, 1);
    assert_eq!(native.remote_writes, 0);
    Ok(())
}

#[test]
fn retained_favorite_fingerprints_never_authorize_an_old_move_revision() -> Result<(), String> {
    let signature = FileSignature {
        sha256: "a".repeat(64),
        bytes: 12,
    };
    let mut state = state();
    state.receipts.push(TransferReceipt {
        id: "move".into(),
        created_at: 10.0,
        phase: TransferPhase::Copied,
        intent: TransferIntent::Move,
        source: vec![asset(Provider::Apple)],
        destination: vec![asset(Provider::Immich)],
        destination_provider: Provider::Immich,
        destination_scope: "remote".into(),
        signatures: std::collections::BTreeSet::from([signature.clone()]),
    });
    let core = core(state);
    let mut native = Native::new(Fault::None);
    native.run(&core, favorite_event(&[Provider::Apple]))?;
    assert!(core.view().error.is_none());
    let view = core.view();
    let fresh = view.state.snapshots[0].assets[0].clone();
    assert!(fresh.fingerprints_complete());
    let receipt = &view.state.receipts[0];
    assert_eq!(receipt.source[0].revision, "before");
    assert_eq!(receipt.phase, TransferPhase::Copied);
    let mut bundle = TransferBundle {
        files: vec![TransferFile {
            resource: fresh.resources[0].clone(),
            path: "/tmp/photo.jpg".into(),
            signature,
        }],
        assets: vec![fresh],
    };
    // Isolate the revision check from the different favorite value.
    bundle.assets[0].is_favorite = receipt.source[0].is_favorite;
    let error = verify_source(receipt, &mut bundle)
        .err()
        .ok_or("old Move accepted")?;
    assert!(error.contains("コピー後に転送元が変更"));
    Ok(())
}

#[test]
fn favorite_reports_unknown_apple_visibility_before_the_pending_trash_fence() {
    let mut state = state();
    let apple = asset(Provider::Apple);
    // A full post-delete scan no longer contains the asset, but the lost result
    // leaves the deletion journal pending.
    state.snapshots[0].assets.clear();
    state.pending_apple_trash.push(AppleTrashOperation {
        id: ID.into(),
        scope: apple.key.scope.clone(),
        assets: vec![apple],
        outcome: AppleTrashOutcome::Unknown,
        visibility: None,
    });
    let core = core(state);
    let effects = core.process_event(favorite_event(&[Provider::Apple]));
    assert_eq!(
        core.view().error.as_deref(),
        Some("Apple Photos の可視性を確認して一覧を更新してください。")
    );
    assert!(effects.is_empty(), "favorite must not issue any I/O");
}

#[test]
fn favorite_rejects_stale_scopes_and_insufficient_access_before_any_write() -> Result<(), String> {
    for provider in [Provider::Apple, Provider::Immich] {
        for access in [
            ScanAccess::Full,
            ScanAccess::Limited,
            ScanAccess::Unavailable,
        ] {
            let mut state = state();
            let index = usize::from(provider == Provider::Immich);
            state.snapshots[index].access = access;
            if access == ScanAccess::Full {
                // Snapshot membership alone must not authorize an old scope.
                state.snapshots[index].scope = "stale".into();
                state.snapshots[index].assets[0].key.scope = "stale".into();
            }
            let keys = state
                .snapshots
                .iter()
                .flat_map(|s| &s.assets)
                .map(|a| a.key.clone())
                .collect();
            let expected_apple = vec![(&state.snapshots[0].assets[0]).into()];
            let core = core(state);
            let mut native = Native::new(Fault::None);
            native.run(
                &core,
                Event::SetFavorite {
                    keys,
                    value: true,
                    expected_apple,
                },
            )?;
            let expected = match (provider, access) {
                (Provider::Apple, ScanAccess::Full | ScanAccess::Unavailable) => {
                    "Apple Photos の可視性を確認して一覧を更新してください。"
                }
                (_, ScanAccess::Full) => "選択した写真を確認できません。一覧を更新してください。",
                _ => "選択した写真をフルアクセスの一覧で確認してください。",
            };
            assert_eq!(core.view().error.as_deref(), Some(expected));
            assert_eq!(native.apple_writes + native.remote_writes, 0);
            assert!(core.commits().is_empty());
        }
    }
    Ok(())
}

#[test]
fn ambiguous_immich_catalog_blocks_every_selected_favorite_write() -> Result<(), String> {
    for access in [ScanAccess::Full, ScanAccess::Unavailable] {
        let mut state = state();
        let mut duplicate = state.snapshots[1].clone();
        duplicate.access = access;
        duplicate.assets.clear();
        state.snapshots.push(duplicate);
        let core = core(state);
        let mut native = Native::new(Fault::None);
        native.run(&core, favorite_event(&[Provider::Apple, Provider::Immich]))?;
        assert_eq!(
            core.view().error.as_deref(),
            Some("選択した写真を確認できません。一覧を更新してください。")
        );
        assert_eq!(native.apple_writes + native.remote_writes, 0);
        assert!(core.commits().is_empty());
    }
    Ok(())
}

#[test]
fn uncertain_or_invalid_favorite_results_disable_writes_until_refresh() -> Result<(), String> {
    for fault in [
        Fault::Duplicate,
        Fault::Missing,
        Fault::WrongKey,
        Fault::WrongValue,
        Fault::LostNativeResponse,
    ] {
        let core = core(state());
        let mut native = Native::new(fault);
        native.run(&core, favorite_event(&[Provider::Apple]))?;
        assert!(core.view().error.is_some());
        assert!(native.apple.is_favorite); // Native write may already be committed.
        assert_eq!(
            core.view().state.snapshots[0].access,
            ScanAccess::Unavailable
        );
        let original = asset(Provider::Apple);
        assert_eq!(
            core.catalog
                .read(|tx| tx.asset(&original.key))
                .map_err(|e| e.to_string())?,
            Some(original)
        );
        native.run(&core, favorite_event(&[Provider::Apple]))?;
        assert_eq!(native.apple_writes, 1);
        native.fault = Fault::None;
        native.run(
            &core,
            Event::Refresh {
                permission: false,
                now: 20.0,
                time_zone: None,
            },
        )?;
        assert!(core.view().error.is_none());
        let refreshed = core.view();
        let seen = &refreshed.photos[0]
            .assets
            .iter()
            .find(|a| a.key.provider == Provider::Apple)
            .ok_or("missing refreshed Apple asset")?;
        native.run(
            &core,
            Event::SetFavorite {
                keys: vec![seen.key.clone()],
                value: false,
                expected_apple: vec![(*seen).into()],
            },
        )?;
        assert!(core.view().error.is_none());
        assert_eq!(native.apple_writes, 2);
        assert!(!native.apple.is_favorite);
    }
    Ok(())
}

#[test]
fn changed_original_inventory_never_inherits_favorite_fingerprints() -> Result<(), String> {
    let core = core(state());
    let mut native = Native::new(Fault::ChangedInventory);
    native.run(&core, favorite_event(&[Provider::Apple]))?;
    assert!(core.view().error.is_none());
    let fresh = &core.view().state.snapshots[0].assets[0];
    assert_eq!(fresh.revision, "after");
    assert_eq!(fresh.resources[0].name, "changed.jpg");
    assert!(fresh.resources[0].sha1.is_none());
    assert!(fresh.resources[0].bytes.is_none());
    assert_eq!(core.view().photos.len(), 2);
    Ok(())
}

#[test]
fn failed_favorite_persistence_disables_the_current_session() -> Result<(), String> {
    for provider in [Provider::Apple, Provider::Immich] {
        let core = core(state());
        let mut native = Native::new(Fault::None);
        core.reject_next_commit()?;
        native.run(&core, favorite_event(&[provider]))?;
        assert!(core.view().error.is_some());
        let index = usize::from(provider == Provider::Immich);
        assert_eq!(
            core.view().state.snapshots[index].access,
            ScanAccess::Unavailable
        );
        native.run(&core, favorite_event(&[provider]))?;
        assert_eq!(native.apple_writes + native.remote_writes, 1);
        let original = asset(provider);
        assert_eq!(
            core.catalog
                .read(|tx| tx.asset(&original.key))
                .map_err(|e| e.to_string())?,
            Some(original)
        );
    }
    Ok(())
}

#[test]
fn uncertain_remote_favorite_preserves_the_verified_apple_result() -> Result<(), String> {
    let core = core(state());
    let mut native = Native::new(Fault::LostRemoteResponse);
    native.run(&core, favorite_event(&[Provider::Apple, Provider::Immich]))?;
    let view = core.view();
    assert!(view.error.is_some());
    assert!(view.state.snapshots[0].assets[0].is_favorite);
    assert!(view.state.snapshots[0].assets[0].fingerprints_complete());
    assert_eq!(view.state.snapshots[0].access, ScanAccess::Full);
    assert_eq!(view.state.snapshots[1].access, ScanAccess::Unavailable);
    assert!(native.remote_favorite);
    assert_eq!(
        view.state.receipts,
        [] as [suwop_core::domain::TransferReceipt; 0]
    );
    native.run(&core, favorite_event(&[Provider::Apple, Provider::Immich]))?;
    assert_eq!(native.apple_writes, 1);
    assert_eq!(native.remote_writes, 1);
    Ok(())
}

#[test]
fn stale_ui_favorite_intent_does_not_submit_a_write() -> Result<(), String> {
    let core = core(state());
    let mut native = Native::new(Fault::None);
    let apple = asset(Provider::Apple);
    let event = serde_json::from_value(json!({
        "type": "setFavorite", "keys": [apple.key], "value": true,
        "expectedApple": [{"key": apple.key, "revision": apple.revision, "isFavorite": true}]
    }))
    .map_err(|e| e.to_string())?;
    native.run(&core, event)?;
    assert_eq!(native.apple_writes, 0);
    assert!(
        core.view()
            .error
            .as_deref()
            .is_some_and(|e| e.contains("一覧を更新"))
    );
    Ok(())
}

#[test]
fn apple_favorite_decision_rejects_any_stale_member_in_the_native_batch() {
    use suwop_core::apple_write::{AppleFavoriteWitness, AppleWriteCheck};
    let first = asset(Provider::Apple);
    let mut second = first.clone();
    second.key.asset_id = "second".into();
    let expected = vec![
        AppleFavoriteWitness::from(&first),
        AppleFavoriteWitness::from(&second),
    ];
    for (observed, accepted) in [
        (vec![second.clone(), first.clone()], true),
        (vec![first.clone(), second.clone(), first.clone()], false),
        (vec![first.clone()], false),
        (vec![first.clone(), first.clone()], false),
        (
            vec![
                first.clone(),
                StoredAsset {
                    is_favorite: !second.is_favorite,
                    ..second.clone()
                },
            ],
            false,
        ),
        (
            vec![
                first.clone(),
                StoredAsset {
                    revision: "new revision".into(),
                    ..second.clone()
                },
            ],
            false,
        ),
        (
            vec![
                first,
                StoredAsset {
                    apple_visibility: suwop_core::domain::AppleVisibility::Hidden,
                    ..second
                },
            ],
            false,
        ),
    ] {
        let result = AppleWriteCheck::Favorite {
            expected: expected.clone(),
            observed,
        }
        .validate();
        if accepted {
            assert_eq!(result, Ok(()));
        } else {
            assert!(result.is_err_and(|message| message.contains("一覧を更新")));
        }
    }
}

#[test]
fn stale_native_favorite_is_reported_without_automatic_retry() -> Result<(), String> {
    let core = core(state());
    let mut native = Native::new(Fault::None);
    native.apple.is_favorite = true;
    native.run(&core, favorite_event(&[Provider::Apple]))?;
    assert_eq!(native.apple_writes, 0);
    assert!(
        !core
            .catalog
            .read(|tx| tx.asset(&native.apple.key))
            .map_err(|e| e.to_string())?
            .ok_or("asset")?
            .is_favorite
    );
    assert!(
        core.view()
            .error
            .as_deref()
            .is_some_and(|error| error.contains("一覧を更新"))
    );
    assert_eq!(
        core.view().state.snapshots[0].access,
        ScanAccess::Unavailable
    );
    Ok(())
}

#[test]
fn only_an_exact_apple_favorite_readback_preserves_the_content_generation() -> Result<(), String> {
    for fault in [Fault::FavoriteOnly, Fault::None, Fault::LostNativeResponse] {
        let mut fixture = state();
        fixture.snapshots.truncate(1);
        let core = super::common::seeded_test_core(
            TestApp,
            TestLibrary {
                state: fixture,
                model: suwop_core::app::Model {
                    ready: true,
                    ..Default::default()
                },
            },
        );
        let before = core.view().private_content_revision;
        Native::new(fault).run(&core, favorite_event(&[Provider::Apple]))?;
        let after = core.view();
        assert_eq!(
            after.error.is_some(),
            matches!(fault, Fault::LostNativeResponse)
        );
        assert_eq!(
            after.private_content_revision == before,
            matches!(fault, Fault::FavoriteOnly)
        );
    }
    Ok(())
}
