use super::common::TestCore;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use suwop_core::{
    app::{CatalogFixture, Effect, Event, ShellOperation, ShellResponse, TestApp, TestLibrary},
    domain::{
        AssetKey, LibrarySnapshot, Provider, ScanAccess, TransferIntent, TransferPhase,
        TransferReceipt,
    },
    immich::{Asset, HttpRequest, HttpResponse, Session, Version},
    query::LibrarySummary,
    session::SessionSnapshot,
    trash::{TrashAction, TrashIdentity, TrashItem, TrashSnapshot},
};
use suwop_repository::journal::JournalFamily;
const PHOTO: &str = "11111111-1111-4111-8111-111111111111";
const OWNER: &str = "22222222-2222-4222-8222-222222222222";
const OP: &str = "33333333-3333-4333-8333-333333333333";

pub(super) fn native(trashed: bool) -> Value {
    json!({"id":PHOTO,"ownerId":OWNER,"type":"IMAGE","originalFileName":"edited.jpg","checksum":"1111111111111111111111111111111111111111","fileCreatedAt":"2025-07-01T00:00:00Z","fileModifiedAt":"2025-07-01T00:00:00Z","updatedAt":"revision-1","isFavorite":true,"isOffline":false,"isTrashed":trashed,"isEdited":true,"libraryId":null,"exifInfo":{"fileSizeInByte":12,"dateTimeOriginal":"2025-07-01T00:00:00Z","latitude":35.0,"longitude":139.0}})
}
fn asset(value: &Value) -> Result<Asset, String> {
    serde_json::from_value(value.clone()).map_err(|error| error.to_string())
}
fn key() -> AssetKey {
    AssetKey {
        provider: Provider::Immich,
        scope: "remote".into(),
        asset_id: PHOTO.into(),
    }
}
fn state(trashed: bool) -> Result<CatalogFixture, String> {
    let remote = asset(&native(trashed))?;
    let mut apple = remote.record("apple", None, None);
    apple.key.provider = Provider::Apple;
    apple.key.asset_id = "apple-copy".into();
    apple.is_offline = false;
    apple.deletion_blockers.clear();
    Ok(CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        snapshots: vec![
            LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                access: ScanAccess::Full,
                assets: vec![apple],
                scanned_at: Some(10.0),
            },
            LibrarySnapshot {
                provider: Provider::Immich,
                scope: "remote".into(),
                access: ScanAccess::Full,
                assets: if trashed {
                    vec![]
                } else {
                    vec![remote.record("remote", None, None)]
                },
                scanned_at: Some(10.0),
            },
        ],
        trash: Some(TrashSnapshot {
            scope: "remote".into(),
            verified: true,
            items: if trashed {
                vec![TrashItem {
                    asset: remote.record("remote", None, None),
                    identity: TrashIdentity::from_asset("remote", &remote)?,
                }]
            } else {
                vec![]
            },
        }),
        ..CatalogFixture::default()
    })
}
fn core(state: CatalogFixture) -> TestCore {
    with_session(state, session())
}
fn with_session(state: CatalogFixture, remote: Session) -> TestCore {
    TestCore::new_with(
        TestApp,
        TestLibrary {
            state,
            model: suwop_core::app::Model {
                ready: true,
                session: Some(remote),
                ..suwop_core::app::Model::default()
            },
        },
    )
}
fn change(action: TrashAction) -> Event {
    Event::ChangeTrash {
        keys: vec![key()],
        action,
        id: OP.into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fault {
    Cancel,
    Disabled,
    ZeroDays,
    Foreign,
    ChangeDuringConfirmation,
    ChangePolicy,
    StartSaveFailure,
    FinishSaveFailure,
    LoseWrite,
    LoseReadback,
    InvalidRestoreCount,
    CancelApple,
    ChangedExport,
    RestoredEarly,
    LostApple,
}

#[derive(Default)]
struct Shell {
    steps: Vec<&'static str>,
    apple_writes: usize,
    faults: BTreeSet<Fault>,
    photo: Value,
    extra: BTreeMap<String, Value>,
    requests: Vec<HttpRequest>,
    persisted: Vec<CatalogFixture>,
    journal: Option<CatalogFixture>,
    writes: usize,
    policies: usize,
    pages: Vec<Value>,
}
impl Shell {
    fn new(trashed: bool) -> Self {
        Self {
            photo: native(trashed),
            ..Self::default()
        }
    }
    fn run(&mut self, core: &TestCore, event: Event) -> Result<(), String> {
        if self.faults.contains(&Fault::StartSaveFailure) {
            core.reject(JournalFamily::Trash, 1);
        }
        if self.faults.contains(&Fault::FinishSaveFailure) {
            core.reject(JournalFamily::Trash, 2);
        }
        let mut effects = core.process_event(event);
        while !effects.is_empty() {
            let Effect::Io(mut request) = effects.remove(0);
            let result = match &request.operation {
                ShellOperation::ConfirmTrash { prompt } => {
                    if !prompt.apple_keys.is_empty() {
                        self.steps.push("confirm remote");
                    }
                    assert!(prompt.names.iter().any(|name| name == "edited.jpg"));
                    assert_eq!(prompt.address, "https://photos.example/api");
                    if self.faults.contains(&Fault::ChangeDuringConfirmation) {
                        self.photo["updatedAt"] = json!("changed");
                    }
                    Ok(json!(!self.faults.contains(&Fault::Cancel)))
                }
                ShellOperation::Http(http) => {
                    if http.url.ends_with("/assets") || http.url.ends_with("/trash/restore/assets")
                    {
                        core.require_stage::<suwop_core::trash::TrashOperation>(|r| r.id == OP);
                        self.persisted.extend(core.commits());
                        self.journal = self.persisted.last().cloned();
                    }
                    self.http(http)
                }
                operation => self.apple_effect(core, operation),
            };
            let (value, error) = match result {
                Ok(value) => (Some(value), None),
                Err(error) => (None, Some(error)),
            };
            effects.extend(
                core.resolve(
                    &mut request,
                    ShellResponse {
                        value,
                        error: error.map(Into::into),
                    },
                )
                .map_err(|error| error.to_string())?,
            );
        }
        Ok(())
    }
    fn apple_effect(
        &mut self,
        core: &TestCore,
        operation: &ShellOperation,
    ) -> Result<Value, String> {
        let mut apple = paired_state()?.snapshots[0].assets[0].clone();
        match operation {
            ShellOperation::AppleTrashInspect { keys, .. } => {
                assert_eq!(keys, std::slice::from_ref(&apple.key));
                Ok(
                    json!({"scope":"apple","fullAccess":true,"assets":[{"asset":apple,"burst":false,"canDelete":true,"fullAccess":true,"live":false,"shared":false}]}),
                )
            }
            ShellOperation::Workspace { .. } => Ok(json!("/tmp/test-only")),
            ShellOperation::Cleanup { .. } => Ok(Value::Null),
            ShellOperation::AppleExport { directory, .. } => {
                self.steps.push("hash");
                if self.faults.contains(&Fault::ChangedExport) {
                    apple.resources[0].sha1 = Some("9".repeat(40));
                }
                let file = suwop_core::domain::TransferFile {
                    resource: apple.resources[0].clone(),
                    path: format!("{directory}/test.jpg"),
                    signature: suwop_core::domain::FileSignature {
                        sha256: "2".repeat(64),
                        bytes: 12,
                    },
                };
                Ok(json!({"assets":[apple],"files":[file]}))
            }
            ShellOperation::ConfirmAppleTrash { prompt } => {
                assert!(prompt.both);
                assert_eq!(self.writes, 1);
                assert_eq!(self.photo["isTrashed"], true);
                self.steps.push("confirm apple");
                if self.faults.contains(&Fault::RestoredEarly) {
                    self.photo["isTrashed"] = json!(false);
                }
                Ok(json!(!self.faults.contains(&Fault::CancelApple)))
            }
            ShellOperation::AppleTrashApply { .. } => {
                core.require_stage::<suwop_core::trash::AppleTrashOperation>(|r| r.id == OP);
                self.steps.push("apple");
                self.apple_writes += 1;
                if self.faults.contains(&Fault::LostApple) {
                    return Err("unknown".into());
                }
                Ok(json!({"applied":true,"error":null}))
            }
            _ => Err(format!("unexpected effect: {operation:?}")),
        }
    }
    fn http(&mut self, request: &HttpRequest) -> Result<Value, String> {
        assert_eq!(
            request.headers.get("x-api-key").map(String::as_str),
            Some("fixture")
        );
        assert!(request.files.is_empty() && request.download_path.is_none());
        self.requests.push(request.clone());
        let mut body = Value::Null;
        if request.url.ends_with("/server/features") {
            body = json!({"trash": !self.faults.contains(&Fault::Disabled)});
        } else if request.url.ends_with("/server/config") {
            self.policies += 1;
            body = json!({"trashDays":if self.faults.contains(&Fault::ZeroDays) {0} else if self.faults.contains(&Fault::ChangePolicy) && self.policies > 1 {1} else {30}});
        } else if request.url.ends_with("/config") {
            assert_eq!(request.method, "GET");
            self.policies += 1;
            body = json!({"trash":{"enabled": !self.faults.contains(&Fault::Disabled), "days":if self.faults.contains(&Fault::ZeroDays) {0} else if self.faults.contains(&Fault::ChangePolicy) && self.policies > 1 {1} else {30}}});
        } else if request.url.contains("/assets/") && request.method == "GET" {
            assert_eq!(request.method, "GET");
            if self.writes > 0 && self.faults.contains(&Fault::LoseReadback) {
                return Err("readback unavailable".into());
            }
            let id = request.url.rsplit('/').next().ok_or("missing id")?;
            body = if id == PHOTO {
                self.photo.clone()
            } else {
                self.extra.get(id).cloned().ok_or("unknown fixture id")?
            };
            if self.faults.contains(&Fault::Foreign) {
                body["ownerId"] = json!("99999999-9999-4999-8999-999999999999");
            }
        } else if request.url.ends_with("/assets") || request.url.ends_with("/trash/restore/assets")
        {
            let saved = self
                .journal
                .as_ref()
                .ok_or("mutation before durable journal")?;
            assert_eq!(saved.pending_trash.len(), 1);
            assert_eq!(saved.pending_trash[0].assets[0].key, key());
            let deleting = request.method == "DELETE";
            let ids: Vec<_> = saved.pending_trash[0]
                .assets
                .iter()
                .map(|asset| asset.key.asset_id.clone())
                .collect();
            assert_eq!(
                request.body,
                Some(if deleting {
                    json!({"ids":ids,"force":false})
                } else {
                    json!({"ids":ids})
                })
            );
            self.steps.push("remote");
            self.writes += 1;
            self.photo["isTrashed"] = json!(deleting);
            self.photo["updatedAt"] = json!("written");
            for id in &ids {
                if let Some(asset) = self.extra.get_mut(id) {
                    asset["isTrashed"] = json!(deleting);
                    asset["updatedAt"] = json!("written");
                }
            }
            if self.faults.contains(&Fault::LoseWrite) {
                return Err("lost mutation response".into());
            }
            if !deleting {
                body = json!({"count": if self.faults.contains(&Fault::InvalidRestoreCount) {0} else {ids.len()}});
            }
        } else if request.url.contains("/asset-files?") {
            body = json!([]);
        } else if request.url.ends_with("/search/metadata") {
            assert_eq!(request.method, "POST");
            assert_eq!(
                request.body.as_ref().ok_or("missing search")?["filter"]["trashedAt"],
                json!({"ne":null})
            );
            if self.pages.is_empty() {
                body = json!({"assets":{"items":[self.photo.clone()],"nextCursor":null}});
            } else {
                body = self.pages.remove(0);
            }
        } else {
            return Err(format!(
                "unexpected request: {} {}",
                request.method, request.url
            ));
        }
        serde_json::to_value(HttpResponse {
            status: 200,
            body,
            path: None,
        })
        .map_err(|error| error.to_string())
    }
}

#[test]
fn explicit_trash_keeps_apple_copy_and_does_not_use_move_receipts() -> Result<(), String> {
    let mut before = state(false)?;
    before.receipts.push(TransferReceipt {
        id: "old-copy".into(),
        created_at: 1.0,
        phase: TransferPhase::Copied,
        intent: TransferIntent::Copy,
        source: before.snapshots[1].assets.clone(),
        destination: before.snapshots[0].assets.clone(),
        destination_provider: Provider::Apple,
        destination_scope: "apple".into(),
        signatures: BTreeSet::new(),
    });
    let receipts = serde_json::to_value(&before.receipts).map_err(|error| error.to_string())?;
    let original_apple = serde_json::to_value(&before.snapshots[0]).map_err(|e| e.to_string())?;
    let core = core(before);
    let mut shell = Shell::new(false);
    shell.run(&core, change(TrashAction::Trash))?;
    let view = core.view();
    assert_eq!(view.error, None);
    assert_eq!(shell.writes, 1);
    assert!(view.state.pending_trash.is_empty());
    assert_eq!(
        serde_json::to_value(&view.state.receipts).map_err(|error| error.to_string())?,
        receipts
    );
    assert_eq!(
        view.state.snapshots[1].assets,
        [] as [suwop_core::domain::StoredAsset; 0]
    );
    assert_eq!(
        serde_json::to_value(&view.state.snapshots[0]).map_err(|e| e.to_string())?,
        original_apple
    );
    assert_eq!(
        view.state
            .trash
            .as_ref()
            .ok_or("missing trash")?
            .items
            .len(),
        1
    );
    Ok(())
}

#[test]
fn restore_verifies_state_and_keeps_original_metadata() -> Result<(), String> {
    let core = core(state(true)?);
    let mut shell = Shell::new(true);
    shell.run(&core, change(TrashAction::Restore))?;
    let view = core.view();
    assert_eq!(view.error, None);
    assert_eq!(shell.writes, 1);
    assert!(view.state.pending_trash.is_empty());
    let restored = view.state.snapshots[1]
        .assets
        .first()
        .ok_or("missing restored photo")?;
    assert!(restored.is_favorite);
    assert_eq!(restored.latitude, Some(35.0));
    assert_eq!(
        restored.resources[0].sha1.as_deref(),
        Some("1111111111111111111111111111111111111111")
    );
    assert!(
        view.state
            .trash
            .as_ref()
            .ok_or("missing trash")?
            .items
            .is_empty()
    );
    Ok(())
}

#[test]
fn refreshed_trash_removes_only_known_deleted_immich_copies_and_preserves_receipts()
-> Result<(), String> {
    const UNRELATED: &str = "44444444-4444-4444-8444-444444444444";
    let mut before = state(false)?;
    before.receipts.push(TransferReceipt {
        id: "old-copy".into(),
        created_at: 1.0,
        phase: TransferPhase::Copied,
        intent: TransferIntent::Copy,
        source: before.snapshots[1].assets.clone(),
        destination: before.snapshots[0].assets.clone(),
        destination_provider: Provider::Apple,
        destination_scope: "apple".into(),
        signatures: BTreeSet::new(),
    });
    let mut other = native(false);
    other["id"] = json!(UNRELATED);
    other["checksum"] = json!("2".repeat(40));
    before.snapshots[1]
        .assets
        .push(asset(&other)?.record("remote", None, None));
    before.snapshots.push(LibrarySnapshot {
        provider: Provider::Immich,
        scope: "other-account".into(),
        access: ScanAccess::Full,
        assets: vec![asset(&native(false))?.record("other-account", None, None)],
        scanned_at: Some(10.0),
    });
    let expected = serde_json::to_value(&before).map_err(|error| error.to_string())?;
    let core = core(before);
    let mut shell = Shell::new(true);
    shell.run(
        &core,
        Event::RefreshTrash {
            now: 1_800_000_000.0,
        },
    )?;
    let view = core.view();
    assert_eq!(view.error, None);
    let actual = serde_json::to_value(&view.state).map_err(|error| error.to_string())?;
    assert_eq!(actual["snapshots"][0], expected["snapshots"][0]);
    assert_eq!(actual["snapshots"][2], expected["snapshots"][2]);
    assert_eq!(actual["receipts"], expected["receipts"]);
    assert_eq!(view.state.snapshots[1].assets.len(), 1);
    assert_eq!(view.state.snapshots[1].assets[0].key.asset_id, UNRELATED);
    assert!(view.state.trash.as_ref().ok_or("missing trash")?.verified);
    assert_eq!(shell.writes, 0);
    assert!(
        core.catalog
            .read(|tx| tx.asset(&key()))
            .map_err(|e| e.to_string())?
            .is_none()
    );
    assert!(
        core.catalog
            .read(|tx| tx.asset(&view.state.snapshots[1].assets[0].key))
            .map_err(|e| e.to_string())?
            .is_some()
    );
    Ok(())
}

#[test]
fn a_trash_that_was_read_again_after_a_change_is_shown() -> Result<(), String> {
    let core = core(state(false)?);
    let reader = suwop_core::app::Model {
        access: core.access.clone(),
        ready: true,
        ..suwop_core::app::Model::with_catalog(core.catalog.clone())
    };
    let shown = || {
        suwop_core::app::Suwop::trash_content_membership(&reader, &[key()]).map(|(keys, _)| keys)
    };
    let mut shell = Shell::new(false);
    shell.photo["visibility"] = json!("timeline");
    let refresh = || Event::RefreshTrash {
        now: 1_800_000_000.0,
    };
    shell.run(&core, change(TrashAction::Trash))?;
    assert_eq!(core.view().error, None);
    assert_eq!(shown(), Some(vec![]));
    shell.run(&core, refresh())?;
    assert_eq!(shown(), Some(vec![key()]));

    shell.run(&core, change(TrashAction::Restore))?;
    assert_eq!(core.view().error, None);
    shell.pages = vec![json!({"assets":{"items":[],"nextCursor":null}})];
    shell.run(&core, refresh())?;
    assert_eq!(core.view().error, None);
    assert_eq!(shown(), Some(vec![]));
    Ok(())
}

#[test]
fn cancelled_foreign_changed_and_disabled_trash_never_write() -> Result<(), String> {
    for mode in 0..7 {
        let core = core(state(false)?);
        let mut shell = Shell::new(false);
        match mode {
            0 => {
                shell.faults.insert(Fault::Cancel);
            }
            1 => {
                shell.faults.insert(Fault::Foreign);
            }
            2 => {
                shell.faults.insert(Fault::ChangeDuringConfirmation);
            }
            3 => {
                shell.faults.insert(Fault::Disabled);
            }
            4 => {
                shell.faults.insert(Fault::ZeroDays);
            }
            5 => {
                shell.faults.insert(Fault::ChangePolicy);
            }
            _ => {
                shell.faults.insert(Fault::StartSaveFailure);
            }
        }
        shell.run(&core, change(TrashAction::Trash))?;
        assert_eq!(shell.writes, 0, "mode {mode}");
        assert!(core.view().state.pending_trash.is_empty());
        if mode == 0 {
            assert_eq!(core.view().error, None);
        } else {
            assert!(core.view().error.is_some(), "mode {mode}");
        }
    }
    Ok(())
}

#[test]
fn only_a_submitted_change_withdraws_the_published_immich_access() -> Result<(), String> {
    for (fault, expected) in [
        (Some(Fault::Cancel), ScanAccess::Full),
        (Some(Fault::Disabled), ScanAccess::Full),
        (Some(Fault::LoseWrite), ScanAccess::Unavailable),
        (None, ScanAccess::Unavailable),
    ] {
        let core = core(state(false)?);
        let reader = suwop_core::app::Model {
            access: core.access.clone(),
            session: Some(session()),
            ready: true,
            ..suwop_core::app::Model::with_catalog(core.catalog.clone())
        };
        let published = || {
            let session = SessionSnapshot::from_model(&reader);
            core.catalog
                .read(|tx| LibrarySummary {}.read(tx, &session, 0))
                .map(|info| info.immich_access)
                .map_err(|error| error.to_string())
        };
        let mut shell = Shell::new(false);
        shell.faults.extend(fault);
        assert_eq!(published()?, Some(ScanAccess::Full));
        shell.run(&core, change(TrashAction::Trash))?;
        assert_eq!(published()?, Some(expected), "{fault:?}");
    }
    Ok(())
}

#[test]
fn uncertain_writes_survive_restart_and_only_readback_unlocks_them() -> Result<(), String> {
    for action in [TrashAction::Trash, TrashAction::Restore] {
        for failure in 0..4 {
            let initial_trash = action == TrashAction::Restore;
            if failure == 3 && action == TrashAction::Trash {
                continue;
            }
            let first = core(state(initial_trash)?);
            let mut shell = Shell::new(initial_trash);
            match failure {
                0 => {
                    shell.faults.insert(Fault::LoseWrite);
                }
                1 => {
                    shell.faults.insert(Fault::LoseReadback);
                }
                2 => {
                    shell.faults.insert(Fault::FinishSaveFailure);
                }
                _ => {
                    shell.faults.insert(Fault::InvalidRestoreCount);
                }
            }
            shell.run(&first, change(action))?;
            assert!(first.view().error.is_some());
            assert_eq!(shell.writes, 1);
            assert_eq!(first.view().state.pending_trash.len(), 1);
            shell.run(&first, change(action))?;
            assert_eq!(shell.writes, 1);
            shell.faults.remove(&Fault::LoseReadback);
            shell.faults.remove(&Fault::FinishSaveFailure);
            let recovered = core(shell.journal.clone().ok_or("missing pending row")?);
            shell.run(
                &recovered,
                Event::Initialize {
                    scope: "apple".into(),
                },
            )?;
            assert_eq!(recovered.view().state.pending_trash.len(), 1);
            assert!(recovered.view().state.trash.is_none_or(|s| !s.verified));
            shell.requests.clear();
            shell.run(&recovered, Event::ResolveTrash { id: OP.into() })?;
            assert_eq!(recovered.view().error, None);
            assert!(recovered.view().state.pending_trash.is_empty());
            assert!(shell.requests.iter().all(|request| request.method == "GET"));
            assert_eq!(shell.writes, 1);
        }
    }
    Ok(())
}

#[test]
fn unreadable_or_opposite_result_never_clears_the_pending_record() -> Result<(), String> {
    let first = core(state(false)?);
    let mut shell = Shell::new(false);
    shell.faults.insert(Fault::LoseWrite);
    shell.run(&first, change(TrashAction::Trash))?;
    shell.photo["isTrashed"] = json!(false);
    shell.run(&first, Event::ResolveTrash { id: OP.into() })?;
    assert!(first.view().error.is_some());
    assert_eq!(first.view().state.pending_trash.len(), 1);
    assert_eq!(shell.writes, 1);
    Ok(())
}

#[test]
fn trash_list_is_complete_skips_partners_and_rejects_repeated_cursors_or_active_rows()
-> Result<(), String> {
    for invalid in 0..5 {
        let core = core(state(false)?);
        let mut shell = Shell::new(true);
        match invalid {
            0 => (),
            1 => shell.photo["isTrashed"] = json!(false),
            2 => shell.photo["ownerId"] = json!("other"),
            3 => {
                shell.pages = vec![
                    json!({"assets":{"items":[],"nextCursor":"repeat"}}),
                    json!({"assets":{"items":[],"nextCursor":"repeat"}}),
                ];
            }
            _ => {
                shell.pages =
                    vec![json!({"assets":{"items":[native(true),native(true)],"nextCursor":null}})];
            }
        }
        shell.run(
            &core,
            Event::RefreshTrash {
                now: 1_800_000_000.0,
            },
        )?;
        let view = core.view();
        if invalid == 0 || invalid == 2 {
            assert!(view.state.trash.as_ref().ok_or("missing list")?.verified);
            assert_eq!(view.error, None);
            assert_eq!(
                view.state.trash.as_ref().ok_or("missing list")?.items.len(),
                usize::from(invalid == 0)
            );
        } else {
            assert!(view.error.is_some());
            assert!(!view.state.trash.as_ref().ok_or("missing cache")?.verified);
        }
        assert_eq!(shell.writes, 0);
    }
    Ok(())
}

#[test]
fn partner_only_pages_do_not_hide_owned_trash_on_later_pages() -> Result<(), String> {
    let core = core(state(false)?);
    let mut shell = Shell::new(true);
    let mut partner = native(true);
    partner["ownerId"] = json!("other");
    shell.pages = vec![
        json!({"assets":{"items":[partner],"nextCursor":"owned-next"}}),
        json!({"assets":{"items":[native(true)],"nextCursor":null}}),
    ];
    shell.run(
        &core,
        Event::RefreshTrash {
            now: 1_800_000_000.0,
        },
    )?;
    let view = core.view();
    assert_eq!(view.error, None);
    let snapshot = view.state.trash.as_ref().ok_or("missing list")?;
    assert!(snapshot.verified);
    assert_eq!(snapshot.items.len(), 1);
    assert_eq!(snapshot.items[0].identity.key, key());
    assert_eq!(shell.requests.len(), 2);
    assert_eq!(
        shell.requests[1].body.as_ref().ok_or("missing search")?["cursor"],
        "owned-next"
    );
    assert_eq!(shell.writes, 0);
    Ok(())
}

#[test]
fn trash_preserves_server_date_order_across_pages_instead_of_uuid_order() -> Result<(), String> {
    const NEWEST: &str = "99999999-9999-4999-8999-999999999999";
    const OLDEST: &str = "44444444-4444-4444-8444-444444444444";
    let core = core(state(false)?);
    let mut shell = Shell::new(true);
    let mut newest = native(true);
    newest["id"] = json!(NEWEST);
    newest["fileCreatedAt"] = json!("2026-01-01T00:00:00Z");
    let mut oldest = native(true);
    oldest["id"] = json!(OLDEST);
    oldest["fileCreatedAt"] = json!("2024-01-01T00:00:00Z");
    shell.pages = vec![
        json!({"assets":{"items":[newest,native(true)],"nextCursor":"oldest"}}),
        json!({"assets":{"items":[oldest],"nextCursor":null}}),
    ];
    shell.run(
        &core,
        Event::RefreshTrash {
            now: 1_800_000_000.0,
        },
    )?;
    let view = core.view();
    assert_eq!(view.error, None);
    let snapshot = view.state.trash.as_ref().ok_or("missing list")?;
    assert!(snapshot.verified);
    assert_eq!(
        snapshot
            .items
            .iter()
            .map(|item| item.identity.key.asset_id.as_str())
            .collect::<Vec<_>>(),
        [NEWEST, PHOTO, OLDEST]
    );
    assert_eq!(shell.writes, 0);
    Ok(())
}

#[test]
fn wrong_scope_provider_and_duplicate_keys_are_denied_before_network() -> Result<(), String> {
    for keys in [
        vec![],
        vec![key(), key()],
        vec![AssetKey {
            scope: "other".into(),
            ..key()
        }],
        vec![AssetKey {
            provider: Provider::Apple,
            scope: "apple".into(),
            ..key()
        }],
    ] {
        let core = core(state(false)?);
        let mut shell = Shell::new(false);
        shell.run(
            &core,
            Event::ChangeTrash {
                keys,
                action: TrashAction::Trash,
                id: OP.into(),
            },
        )?;
        assert!(core.view().error.is_some());
        assert!(shell.requests.is_empty());
        assert_eq!(shell.writes, 0);
    }
    Ok(())
}

#[test]
fn trash_with_ambiguous_current_snapshots_does_not_submit_or_persist() -> Result<(), String> {
    let mut state = state(false)?;
    let mut duplicate = state.snapshots[1].clone();
    duplicate.assets.clear();
    state.snapshots.push(duplicate);
    let core = core(state);
    let mut shell = Shell::new(false);
    shell.run(&core, change(TrashAction::Trash))?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.writes, 0);
    assert!(shell.persisted.is_empty());
    Ok(())
}

#[test]
fn bulk_trash_and_restore_validate_every_selected_owner_before_writing() -> Result<(), String> {
    const SECOND: &str = "44444444-4444-4444-8444-444444444444";
    for action in [TrashAction::Trash, TrashAction::Restore] {
        for foreign_second in [false, true] {
            let trashed = action == TrashAction::Restore;
            let mut additional = native(trashed);
            additional["id"] = json!(SECOND);
            additional["originalFileName"] = json!("second.jpg");
            additional["checksum"] = json!("2".repeat(40));
            let mut library = state(trashed)?;
            let second = asset(&additional)?;
            if trashed {
                library
                    .trash
                    .as_mut()
                    .ok_or("missing trash")?
                    .items
                    .push(TrashItem {
                        asset: second.record("remote", None, None),
                        identity: TrashIdentity::from_asset("remote", &second)?,
                    });
            } else {
                library.snapshots[1]
                    .assets
                    .push(second.record("remote", None, None));
            }
            if foreign_second {
                additional["ownerId"] = json!("other");
            }
            let core = core(library);
            let mut shell = Shell::new(trashed);
            shell.extra.insert(SECOND.into(), additional);
            shell.run(
                &core,
                Event::ChangeTrash {
                    keys: vec![
                        key(),
                        AssetKey {
                            asset_id: SECOND.into(),
                            ..key()
                        },
                    ],
                    action,
                    id: OP.into(),
                },
            )?;
            assert_eq!(shell.writes, usize::from(!foreign_second));
            assert_eq!(core.view().error.is_some(), foreign_second);
            if !foreign_second {
                assert!(core.view().state.pending_trash.is_empty());
            }
        }
    }
    Ok(())
}

#[test]
fn refreshing_a_pending_restore_does_not_unlock_favorites_or_album_membership() -> Result<(), String>
{
    use suwop_core::albums::{AlbumAction, AlbumEdit, AlbumKey};
    let first = core(state(true)?);
    let mut shell = Shell::new(true);
    shell.faults.insert(Fault::LoseWrite);
    shell.run(&first, change(TrashAction::Restore))?;
    let mut refreshed = shell.journal.clone().ok_or("missing journal")?;
    refreshed.snapshots[1].access = ScanAccess::Full;
    refreshed.snapshots[1].assets = vec![asset(&shell.photo)?.record("remote", None, None)];
    let recovered = core(refreshed);
    for event in [
        Event::SetFavorite {
            keys: vec![key()],
            value: false,
            expected_apple: vec![],
        },
        Event::EditAlbum {
            key: AlbumKey {
                provider: Provider::Immich,
                scope: "remote".into(),
                album_id: OP.into(),
            },
            edit: AlbumEdit {
                action: AlbumAction::Add,
                keys: vec![key()],
                title: None,
            },
        },
    ] {
        shell.requests.clear();
        shell.run(&recovered, event)?;
        assert!(recovered.view().error.is_some());
        assert!(shell.requests.is_empty());
        assert_eq!(shell.writes, 1);
    }
    Ok(())
}

pub(super) fn session() -> Session {
    Session {
        ordinary_content_guard: None,
        ordinary_content_context: None,
        endpoint: "https://photos.example/api".into(),
        key: "fixture".into(),
        user_id: OWNER.into(),
        scope: "remote".into(),
        version: Version {
            major: 3,
            minor: 2,
            patch: 4,
        },
    }
}

#[test]
fn legacy_trash_requires_verified_release_and_stable_nonzero_retention() -> Result<(), String> {
    for fault in [
        Fault::Disabled,
        Fault::ZeroDays,
        Fault::ChangePolicy,
        Fault::Foreign,
    ] {
        let mut remote = session();
        remote.version = Version {
            major: 2,
            minor: 7,
            patch: 5,
        };
        let core = with_session(state(false)?, remote);
        let mut shell = Shell::new(false);
        shell.faults.insert(fault);
        shell.run(&core, change(TrashAction::Trash))?;
        assert!(core.view().error.is_some());
        assert_eq!(shell.writes, 0);
        assert!(core.view().state.pending_trash.is_empty());
    }
    let mut remote = session();
    remote.version = Version {
        major: 2,
        minor: 7,
        patch: 4,
    };
    assert!(remote.supports_trash().is_err());
    Ok(())
}

fn paired_state() -> Result<CatalogFixture, String> {
    let mut library = state(false)?;
    let apple = &mut library.snapshots[0].assets[0];
    apple.apple_visibility = suwop_core::domain::AppleVisibility::Visible;
    apple.immich_visibility = None;
    Ok(library)
}

fn both_event(library: &CatalogFixture) -> Event {
    Event::TrashBoth {
        keys: library
            .snapshots
            .iter()
            .flat_map(|s| s.assets.iter().map(|a| a.key.clone()))
            .collect(),
        id: OP.into(),
    }
}

#[test]
fn both_trash_is_ordered_verified_and_never_retries_partial_failure() -> Result<(), String> {
    for (fault, remote, apple) in [
        (None, 1, 1),
        (Some(Fault::Cancel), 0, 0),
        (Some(Fault::ChangedExport), 0, 0),
        (Some(Fault::LoseWrite), 1, 0),
        (Some(Fault::LoseReadback), 1, 0),
        (Some(Fault::CancelApple), 1, 0),
        (Some(Fault::RestoredEarly), 1, 0),
        (Some(Fault::LostApple), 1, 1),
    ] {
        let library = paired_state()?;
        let event = both_event(&library);
        let core = core(library);
        let mut shell = Shell::new(false);
        shell.faults.extend(fault);
        shell.run(&core, event)?;
        let view = core.view();
        assert_eq!(
            (shell.writes, shell.apple_writes),
            (remote, apple),
            "{fault:?}, {:?}, {:?}",
            view.error,
            shell.steps
        );
        if fault.is_none() {
            assert!(view.error.is_none(), "{:?}", view.error);
            assert_eq!(
                shell.steps,
                ["confirm remote", "hash", "remote", "confirm apple", "apple"]
            );
        }
        if fault == Some(Fault::CancelApple) {
            assert!(view.status.contains("確認済み"));
        }
        if matches!(fault, Some(Fault::LoseWrite | Fault::LoseReadback)) {
            assert_eq!(view.state.pending_trash.len(), 1);
            assert!(!shell.steps.contains(&"confirm apple"));
        }
        if fault == Some(Fault::LostApple) {
            assert_eq!(view.state.pending_apple_trash.len(), 1);
        }
    }
    Ok(())
}
#[test]
fn both_trash_rejects_candidates_missing_members_and_partial_raw_pairs_before_confirm()
-> Result<(), String> {
    for mode in 0..4 {
        let mut library = paired_state()?;
        let apple = &mut library.snapshots[0].assets[0];
        match mode {
            0 => apple.resources[0].sha1 = None,
            1 => apple.resources[0].sha1 = Some("2".repeat(40)),
            2 => {
                let mut raw = apple.resources[0].clone();
                raw.id = "raw".into();
                raw.role = suwop_core::domain::ResourceRole::RawImage;
                raw.sha1 = Some("3".repeat(40));
                apple.resources.push(raw);
            }
            _ => {}
        }
        let mut event = both_event(&library);
        if mode == 3
            && let Event::TrashBoth { keys, .. } = &mut event
        {
            keys.pop();
        }
        let core = core(library);
        let mut shell = Shell::new(false);
        shell.run(&core, event)?;
        assert!(core.view().error.is_some());
        assert_eq!(shell.steps, [] as [&str; 0]);
    }
    Ok(())
}
