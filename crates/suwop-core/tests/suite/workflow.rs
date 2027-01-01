mod apple_hints;
mod auto_index;
mod raw_pair;
use super::common;
use super::common::{TestCore, described};
use crux_core::App;
use serde_json::{Value, json};
use suwop_core::{
    app::{
        CatalogFixture, Effect, Event, ShellFailure, ShellOperation, ShellResponse, TestApp,
        TestLibrary,
    },
    domain::{
        AppleVisibility, AssetKey, FileSignature, LibrarySnapshot, PhotoResource, Provider,
        ResourceRole, ScanAccess, StoredAsset, TransferBundle, TransferFile, TransferIntent,
        TransferPhase,
    },
    immich::{HttpResponse, Session, Version},
    metadata::{AssetMetadata, AssetMetadataEntry, AssetPerson},
    protection::PersistentProtectedEntry,
    workflow::HashResult,
};

const ID: &str = "11111111-1111-4111-8111-111111111111";
const OWNER: &str = "22222222-2222-4222-8222-222222222222";
const SHA1: &str = "1111111111111111111111111111111111111111";
#[derive(Clone, Copy, Default)]
enum UploadFault {
    #[default]
    None,
    Read,
    Wait,
    Expired,
    PutLostApplied,
    PutLostUnapplied,
    CreatedJournal,
    StartedJournal,
    ConfirmChanged,
    Duplicate,
    WrongIdentity,
    ForgetJournal,
    IntentJournal,
    PostLost,
    IntentForgetJournal,
}
#[derive(Clone, Copy)]
enum ObserveWrite {
    Post,
    Created,
    Put,
    /// Apple access changes right after `DeletingSource` is saved.
    Deletion,
}
struct Shell {
    pair: Option<raw_pair::Pair>,
    apple_scan: Option<Result<Value, ShellFailure>>,
    source: TransferBundle,
    deleted: usize,
    catalog: Option<std::sync::Arc<suwop_repository::Catalog>>,
    uncertain_delete: bool,
    target_changed: bool,
    sidecar: bool,
    location: Option<(f64, f64)>,
    writes: usize,
    order: Vec<&'static str>,
    upload_fault: UploadFault,
    metadata_writes: usize,
    confirm: Option<bool>,
    journal: Option<CatalogFixture>,
    capture_date: String,
    http_requests: usize,
    uploaded_name: String,
    uploaded_marker: Value,
    observe_write: Option<ObserveWrite>,
    reconciliation: Option<Value>,
    /// Native facts returned by the fake Immich inventory.
    remote_listing: Vec<Value>,
    remote_details: Option<Value>,
    pages: std::collections::VecDeque<Value>,
}
impl Shell {
    fn new() -> Self {
        let resource = PhotoResource {
            id: "0".into(),
            name: "test.jpg".into(),
            role: ResourceRole::Image,
            sha1: Some(SHA1.into()),
            bytes: Some(12),
        };
        let a = StoredAsset {
            name: "test.jpg".into(),
            captured_at: Some(10.0),
            resources: vec![resource.clone()],
            ..common::stored_asset(AssetKey {
                provider: Provider::Apple,
                scope: "apple".into(),
                asset_id: "photo".into(),
            })
        };
        Self {
            apple_scan: None,
            pair: None,
            source: TransferBundle {
                assets: vec![a],
                files: vec![TransferFile {
                    resource,
                    path: "/tmp/test".into(),
                    signature: FileSignature {
                        sha256: "a".repeat(64),
                        bytes: 12,
                    },
                }],
            },
            deleted: 0,
            catalog: None,
            uncertain_delete: false,
            target_changed: false,
            sidecar: false,
            location: None,
            writes: 0,
            order: vec![],
            upload_fault: UploadFault::None,
            metadata_writes: 0,
            confirm: Some(true),
            journal: None,
            capture_date: "1970-01-01T00:00:10Z".into(),
            http_requests: 0,
            uploaded_name: "test.jpg".into(),
            uploaded_marker: Value::Null,
            observe_write: None,
            reconciliation: None,
            remote_listing: Vec::new(),
            remote_details: None,
            pages: std::collections::VecDeque::new(),
        }
    }
    fn handle(&mut self, operation: ShellOperation) -> Result<Value, ShellFailure> {
        match operation {
            ShellOperation::RandomId => Ok(json!(if self.writes == 0 {
                "33333333-3333-4333-8333-333333333333"
            } else {
                "44444444-4444-4444-8444-444444444444"
            })),
            ShellOperation::AppleFavorite { expected, value } => {
                for a in &mut self.source.assets {
                    if expected.iter().any(|witness| witness.key == a.key) {
                        a.is_favorite = value;
                        a.revision = "favorite-changed".into();
                    }
                }
                serde_json::to_value(&self.source.assets).map_err(|e| e.to_string().into())
            }
            ShellOperation::Workspace { .. } => Ok(json!("/tmp/test-workspace")),
            ShellOperation::Cleanup { .. } => Ok(Value::Null),
            ShellOperation::AppleMetadataObserve { .. } => Ok(described(&self.source.assets)),
            ShellOperation::AppleExport { .. } => {
                serde_json::to_value(&self.source).map_err(|e| e.to_string().into())
            }
            ShellOperation::AppleScanOpen { scope, .. } => {
                self.apple_scan.clone().unwrap_or_else(|| {
                    serde_json::to_value(LibrarySnapshot {
                        provider: Provider::Apple,
                        scope,
                        assets: self.source.assets.clone(),
                        access: ScanAccess::Full,
                        scanned_at: Some(10.0),
                    })
                    .map_err(|e| e.to_string().into())
                })
            }
            ShellOperation::Wait { .. } => {
                if matches!(self.upload_fault, UploadFault::Wait) {
                    Err(ShellFailure::Cancelled)
                } else {
                    Ok(Value::Null)
                }
            }
            ShellOperation::ConfirmUploadResume { .. } => {
                self.order.push("confirm-upload");
                if matches!(self.upload_fault, UploadFault::ConfirmChanged) {
                    self.capture_date = "1970-01-01T00:00:11Z".into();
                }
                self.confirm.map(Value::Bool).ok_or(ShellFailure::Cancelled)
            }
            ShellOperation::ConfirmForgetUpload { .. } => {
                self.order.push("confirm-forget");
                self.confirm.map(Value::Bool).ok_or(ShellFailure::Cancelled)
            }
            ShellOperation::ConfirmForgetUploadIntent { .. } => {
                self.order.push("confirm-forget-intent");
                self.confirm.map(Value::Bool).ok_or(ShellFailure::Cancelled)
            }
            ShellOperation::AppleTrash { .. } => {
                self.order.push("trash");
                self.deleted += 1;
                if self.uncertain_delete {
                    Err("lost response".into())
                } else {
                    Ok(Value::Null)
                }
            }
            ShellOperation::AppleImport(_) => {
                self.order.push("import");
                Ok(json!([self.source.assets[0].key]))
            }
            ShellOperation::HashFile { .. } if self.pair.as_ref().is_some_and(|p| p.raw) => {
                serde_json::to_value(HashResult {
                    sha1: "2".repeat(40),
                    signature: self.source.files[1].signature.clone(),
                })
                .map_err(|e| e.to_string().into())
            }
            ShellOperation::HashFile { .. } => serde_json::to_value(HashResult {
                sha1: SHA1.into(),
                signature: FileSignature {
                    sha256: if self.target_changed {
                        "b".repeat(64)
                    } else {
                        "a".repeat(64)
                    },
                    bytes: 12,
                },
            })
            .map_err(|e| e.to_string().into()),
            ShellOperation::Http(request) => self.http(request).map_err(Into::into),
            ShellOperation::HttpDeletion(request) => {
                assert_eq!(request.method, "DELETE");
                self.http(request).map_err(Into::into)
            }
            _ => Err("unexpected effect".into()),
        }
    }
    fn upload_response(
        &mut self,
        request: &suwop_core::immich::HttpRequest,
    ) -> Result<Value, String> {
        let metadata: Value =
            serde_json::from_str(request.fields.get("metadata").ok_or("no upload marker")?)
                .map_err(|e| e.to_string())?;
        let token = metadata[0]["value"]["token"]
            .as_str()
            .ok_or("no origin token")?;
        if !self.journal.as_ref().is_some_and(|state| {
            state
                .upload_intents
                .iter()
                .any(|intent| intent.token == token)
        }) {
            return Err("POST must be preceded by durable matching intent".into());
        }
        self.writes += 1;
        self.uploaded_name
            .clone_from(&request.files.first().ok_or("no uploaded file")?.filename);
        if !matches!(self.upload_fault, UploadFault::Duplicate) {
            self.uploaded_marker = metadata[0]["value"].clone();
        }
        if matches!(self.upload_fault, UploadFault::PostLost) {
            return Err("lost POST".into());
        }
        Ok(
            json!({"id":ID,"status":if matches!(self.upload_fault, UploadFault::Duplicate) {"duplicate"} else {"created"}}),
        )
    }
    fn http(&mut self, request: suwop_core::immich::HttpRequest) -> Result<Value, String> {
        self.http_requests += 1;
        if self.pair.is_some() {
            return self.pair_http(request);
        }
        let body = if request.url.ends_with("/assets/bulk-upload-check") {
            let token =
                request.body.as_ref().ok_or("no bulk check body")?["assets"][0]["id"].clone();
            self.reconciliation.clone().unwrap_or_else(|| json!({"results":[{"id":token,"action":"reject","reason":"duplicate","assetId":ID,"isTrashed":false}]}))
        } else if request.url.contains("/metadata/suwop.upload-origin.v1") {
            json!({"key":"suwop.upload-origin.v1","value":self.uploaded_marker,"updatedAt":"1970-01-01T00:00:10Z"})
        } else if request.method == "POST" && request.url.ends_with("/assets") {
            self.upload_response(&request)?
        } else if request.method == "PUT" {
            self.metadata_writes += 1;
            if matches!(self.upload_fault, UploadFault::PutLostUnapplied) {
                return Err("lost PUT".into());
            }
            if let Some(body) = request.body {
                self.location = body["latitude"].as_f64().zip(body["longitude"].as_f64());
                if let Some(date) = body["dateTimeOriginal"].as_str() {
                    self.capture_date = date.into();
                }
            }
            if matches!(self.upload_fault, UploadFault::PutLostApplied) {
                return Err("lost PUT".into());
            }
            Value::Null
        } else if request.url.contains("asset-files") {
            if self.sidecar {
                json!([{"id":ID,"type":"sidecar","path":"test.xmp"}])
            } else {
                json!([])
            }
        } else if request.url.ends_with("/sync/full-sync") {
            self.pages.pop_front().unwrap_or_else(|| json!([]))
        } else if request.url.ends_with("/search/metadata") {
            self.pages.pop_front().unwrap_or_else(
                || json!({"assets":{"items":self.remote_listing,"nextCursor":null}}),
            )
        } else if request.method == "DELETE" {
            self.order.push("trash");
            self.deleted += 1;
            if self.uncertain_delete {
                return Err("lost response".into());
            }
            Value::Null
        } else if request.download_path.is_some() {
            assert_eq!(
                serde_json::to_value(&request)
                    .ok()
                    .map(|v| v["downloadByteLimit"].clone()),
                Some(json!(12))
            );
            Value::Null
        } else {
            if matches!(self.upload_fault, UploadFault::Read) {
                return Err("read failed".into());
            }
            self.remote_details
                .clone()
                .unwrap_or_else(|| self.remote_asset())
        };
        serde_json::to_value(HttpResponse {
            status: 200,
            body,
            path: request.download_path,
        })
        .map_err(|e| e.to_string())
    }
    fn remote_asset(&self) -> Value {
        let date = if matches!(self.upload_fault, UploadFault::Wait | UploadFault::Expired) {
            None
        } else {
            Some(&self.capture_date)
        };
        let checksum = if matches!(self.upload_fault, UploadFault::WrongIdentity) {
            "b".repeat(40)
        } else {
            SHA1.into()
        };
        json!({"id":ID,"ownerId":OWNER,"type":"IMAGE","originalFileName":self.uploaded_name,"checksum":checksum,"fileCreatedAt":"1970-01-01T00:00:10Z","fileModifiedAt":"1970-01-01T00:00:10Z","updatedAt":"1970-01-01T00:00:10Z","isFavorite":false,"isOffline":false,"isTrashed":false,"isEdited":false,"isExternal":false,"exifInfo":{"dateTimeOriginal":date,"fileSizeInByte":12,"latitude":self.location.map(|p| p.0),"longitude":self.location.map(|p| p.1)}})
    }
    fn run(&mut self, core: &TestCore, event: Event) -> Result<(), String> {
        self.catalog = Some(core.catalog.clone());
        match self.upload_fault {
            UploadFault::IntentJournal | UploadFault::IntentForgetJournal => {
                core.reject(suwop_repository::journal::JournalFamily::UploadIntent, 1);
            }
            UploadFault::CreatedJournal | UploadFault::ForgetJournal => {
                core.reject(suwop_repository::journal::JournalFamily::PendingUpload, 1);
            }
            UploadFault::StartedJournal => {
                core.reject(suwop_repository::journal::JournalFamily::PendingUpload, 2);
            }
            _ => {}
        }
        if let Some(which @ (ObserveWrite::Post | ObserveWrite::Created | ObserveWrite::Put)) =
            self.observe_write
        {
            self.observe_write = None;
            let generation = core.apple_generation.clone();
            let sink = core.commits.clone();
            suwop_repository::fixture::on_journal_commit(move |c, family, phase| {
                use suwop_repository::journal::JournalFamily;
                let mut snapshot = CatalogFixture::default();
                assert!(super::common::read_journals(c, &mut snapshot).is_ok());
                if let Ok(mut rows) = sink.lock() {
                    rows.push(snapshot);
                }
                if matches!(which, ObserveWrite::Post)
                    && family == JournalFamily::UploadIntent as i64
                    || matches!(which, ObserveWrite::Created)
                        && family == JournalFamily::PendingUpload as i64
                        && phase == suwop_core::immich::UploadPhase::MetadataPending as i64
                    || matches!(which, ObserveWrite::Put)
                        && family == JournalFamily::PendingUpload as i64
                        && phase == suwop_core::immich::UploadPhase::MetadataStarted as i64
                {
                    generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            });
        }
        if matches!(self.observe_write, Some(ObserveWrite::Deletion)) {
            self.observe_write = None;
            let generation = core.apple_generation.clone();
            suwop_repository::fixture::on_receipt_commit(move |phase| {
                if phase == TransferPhase::DeletingSource as i64 {
                    generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            });
        }
        self.drain(core, core.process_event(event))
    }
    fn drain(&mut self, core: &TestCore, mut effects: Vec<Effect>) -> Result<(), String> {
        let mut n = 0;
        loop {
            for snapshot in core.commits() {
                self.order.push("persist");
                self.journal = Some(snapshot);
            }
            if effects.is_empty() {
                break;
            }
            n += 1;
            if n > 500 {
                return Err("effect loop did not terminate".into());
            }
            let Effect::Io(mut request) = effects.remove(0);
            if matches!(
                &request.operation,
                ShellOperation::AppleTrash { .. } | ShellOperation::HttpDeletion(_)
            ) {
                assert_eq!(
                    core.receipt("receipt")?.phase,
                    TransferPhase::DeletingSource,
                    "native deletion requires a committed stage"
                );
            }
            if let ShellOperation::Http(r) = &request.operation {
                if r.method == "POST" && r.url.ends_with("/assets") {
                    let metadata: Value =
                        serde_json::from_str(r.fields.get("metadata").ok_or("metadata")?)
                            .map_err(|e| e.to_string())?;
                    core.require_stage::<suwop_core::immich::UploadIntent>(|i| {
                        metadata[0]["value"]["token"] == i.token
                    });
                } else if r.method == "PUT" {
                    core.require_stage::<suwop_core::immich::PendingUpload>(|p| {
                        p.phase == suwop_core::immich::UploadPhase::MetadataStarted
                            && r.url.ends_with(&p.key.asset_id)
                    });
                }
            }
            let response = match self.handle(request.operation.clone()) {
                Ok(value) => ShellResponse {
                    value: Some(value),
                    error: None,
                },
                Err(e) => ShellResponse {
                    value: None,
                    error: Some(e),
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
fn core() -> TestCore {
    let state = CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        snapshots: vec![LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: Shell::new().source.assets,
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        }],
        ..CatalogFixture::default()
    };
    core_from_state(state)
}
fn core_from_state(state: CatalogFixture) -> TestCore {
    core_connected_to(state, "immich")
}
fn core_connected_to(state: CatalogFixture, scope: &str) -> TestCore {
    core_with_session(state, test_session(scope))
}
fn core_with_session(state: CatalogFixture, session: Session) -> TestCore {
    TestCore::new_with(
        TestApp,
        suwop_core::app::TestLibrary {
            state,
            model: suwop_core::app::Model {
                session: Some(session),
                ready: true,
                ..suwop_core::app::Model::default()
            },
        },
    )
}
fn test_session(scope: &str) -> Session {
    Session {
        ordinary_content_guard: None,
        ordinary_content_context: None,
        endpoint: "https://test/api".into(),
        key: "test".into(),
        user_id: OWNER.into(),
        scope: scope.into(),
        version: Version {
            major: 3,
            minor: 2,
            patch: 4,
        },
    }
}

fn index_failure_model(shell: &Shell) -> TestLibrary {
    let mut assets = shell.source.assets.clone();
    assets[0].resources[0].sha1 = None;
    let mut second = assets[0].clone();
    second.key.asset_id = "second".into();
    assets.push(second);
    let state = CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        snapshots: vec![LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets,
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        }],
        ..CatalogFixture::default()
    };
    suwop_core::app::TestLibrary {
        state,
        model: suwop_core::app::Model {
            ..suwop_core::app::Model::default()
        },
    }
}

#[test]
fn index_counts_failures_but_persists_and_stops_on_cancellation() -> Result<(), String> {
    for cancelled in [false, true] {
        let mut shell = Shell::new();
        let core = super::common::TestCore::catalog_only(index_failure_model(&shell));
        let mut effects = core.process_event(Event::Index { id: "index".into() });
        let [Effect::Io(workspace)] = effects.as_mut_slice() else {
            return Err("missing workspace request".into());
        };
        let mut effects = core
            .resolve(
                workspace,
                ShellResponse {
                    value: Some(json!("/tmp/test-workspace")),
                    error: None,
                },
            )
            .map_err(|error| error.to_string())?;
        let [Effect::Io(export)] = effects.as_mut_slice() else {
            return Err("missing first export".into());
        };
        assert!(matches!(
            export.operation,
            ShellOperation::AppleFingerprint { network: true, .. }
        ));
        let error = if cancelled {
            ShellFailure::Cancelled
        } else {
            ShellFailure::Failed("cancelled".into())
        };
        let effects = core
            .resolve(
                export,
                ShellResponse {
                    value: None,
                    error: Some(error),
                },
            )
            .map_err(|error| error.to_string())?;
        let mut next = effects;
        if cancelled {
            assert!(
                matches!(next.as_slice(), [Effect::Io(request)] if matches!(request.operation, ShellOperation::Cleanup { .. }))
            );
        } else {
            let [Effect::Io(second)] = next.as_mut_slice() else {
                return Err("missing second export".into());
            };
            assert!(matches!(
                second.operation,
                ShellOperation::AppleFingerprint { network: true, .. }
            ));
            next = core
                .resolve(
                    second,
                    ShellResponse {
                        value: None,
                        error: Some("unavailable".into()),
                    },
                )
                .map_err(|error| error.to_string())?;
        }
        shell.drain(&core, next)?;
        if cancelled {
            assert_eq!(core.view().error.as_deref(), Some("処理を中止しました。"));
        } else {
            let view = core.view();
            assert!(view.error.is_none());
            assert_eq!(view.status, "原本の照合が完了しました（失敗 2 件）。");
        }
    }
    Ok(())
}

fn index_assets(
    source: &StoredAsset,
    items: usize,
) -> (Vec<StoredAsset>, PersistentProtectedEntry) {
    let unindexed = |id: String| {
        let mut asset = source.clone();
        asset.key.asset_id = id;
        asset.resources[0].sha1 = None;
        asset
    };
    let mut assets: Vec<_> = (0..items).map(|n| unindexed(n.to_string())).collect();
    let mut hidden = unindexed("hidden".into());
    hidden.apple_visibility = AppleVisibility::Hidden;
    let duplicate = unindexed("duplicate".into());
    let protected = unindexed("protected".into());
    let entry = PersistentProtectedEntry {
        id: "entry".into(),
        key: protected.key.clone(),
    };
    assets.extend([hidden, duplicate.clone(), duplicate, protected]);
    (assets, entry)
}

fn index_model(items: usize) -> Result<(TestLibrary, TransferBundle), String> {
    let Shell { source, .. } = Shell::new();
    let (assets, protected_entry) = index_assets(&source.assets[0], items);
    let model = suwop_core::app::TestLibrary {
        state: CatalogFixture {
            schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
            apple_scope: "apple".into(),
            protected_entries: vec![protected_entry],
            snapshots: vec![LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                assets,
                access: ScanAccess::Full,
                scanned_at: Some(1.0),
            }],
            ..CatalogFixture::default()
        },
        model: suwop_core::app::Model {
            ready: true,
            ..suwop_core::app::Model::default()
        },
    };
    model
        .catalog
        .write(|tx| {
            tx.put_kv("apple.scope", &"apple", None)?;
            let scope = tx.scope(Provider::Apple, "apple")?;
            let scan = tx.begin_scan(scope)?;
            tx.scan_batch(scan, &model.state.snapshots[0].assets, &[])?;
            tx.finish_scan(
                scan,
                &suwop_repository::ScanEnd::Full {
                    access: ScanAccess::Full,
                    scanned_at: 1.,
                    token: None,
                },
            )?;
            tx.set_apple_gate(true)?;
            tx.fixture_journal(&model.state.protected_entries[0])
        })
        .map_err(|e| e.to_string())?;
    model.access.grant(&model.state.snapshots[0]);
    Ok((model, source))
}
#[test]
fn index_counts_eligible_assets_and_publishes_at_checkpoints() -> Result<(), String> {
    const ITEMS: usize = 45;
    let (mut model, source) = index_model(ITEMS)?;
    let keys: Vec<_> = model.state.snapshots[0]
        .assets
        .iter()
        .map(|a| a.key.clone())
        .collect();
    let catalog = model.catalog.clone();
    let indexed = || {
        catalog
            .read(|tx| {
                let mut count = 0;
                for key in &keys {
                    if tx.asset(key)?.is_some_and(|a| a.fingerprints_complete()) {
                        count += 1;
                    }
                }
                Ok(count)
            })
            .map_err(|e| e.to_string())
    };
    let mut command = TestApp.update(Event::Index { id: "index".into() }, &mut model);
    let (mut publications, mut saves, mut counts) = (Vec::new(), Vec::new(), Vec::new());
    let (mut finished, mut cleanup_status) = (0, None);
    for _ in 0..ITEMS + 10 {
        for event in command.events() {
            match &event {
                Event::Progress {
                    status,
                    clear_count_progress,
                    ..
                } => {
                    assert!(clear_count_progress);
                    publications.push(status.clone());
                    saves.push(indexed()?);
                }
                Event::FetchProgress { status } => counts.push(status.clone()),
                Event::Finished { .. } => finished += 1,
                _ => return Err("unexpected Index event".into()),
            }
            assert!(TestApp.update(event, &mut model).is_done());
        }
        let effects: Vec<_> = command.effects().collect();
        if effects.is_empty() {
            break;
        }
        for Effect::Io(mut request) in effects {
            let value = match &request.operation {
                ShellOperation::Workspace { .. } => json!("/tmp/test-workspace"),
                ShellOperation::AppleFingerprint {
                    keys,
                    network: true,
                    ..
                } => {
                    assert_eq!(keys.len(), 1);
                    assert!(keys[0].asset_id.parse::<usize>().is_ok_and(|n| n < ITEMS));
                    let mut export = source.clone();
                    export.assets[0].key = keys[0].clone();
                    json!({"visited":1,"assets":export.assets})
                }
                ShellOperation::Cleanup { .. } => {
                    cleanup_status = Some(TestApp.view(&model).status);
                    Value::Null
                }
                _ => return Err("unexpected Index effect".into()),
            };
            request
                .resolve(ShellResponse {
                    value: Some(value),
                    error: None,
                })
                .map_err(|e| e.to_string())?;
        }
    }

    assert!(command.is_done());
    let measured = (publications.len(), saves.len(), counts.len(), finished);
    assert_eq!(
        measured,
        (4, 4, ITEMS, 1),
        "Index over {ITEMS} items (full progress, persist, count-only, finished)"
    );
    assert_eq!(saves, [1, 21, 41, 45]);
    assert_eq!(publications, ["記録を保存しました。"; 4]);
    assert_eq!(
        counts,
        (1..=ITEMS)
            .map(|n| format!("原本を照合中 {n} / {ITEMS}"))
            .collect::<Vec<_>>()
    );
    assert_eq!(cleanup_status.as_deref(), Some("記録を保存しました。"));
    assert_eq!(indexed()?, ITEMS);
    assert_eq!(model.status, "原本の照合が完了しました（失敗 0 件）。");
    assert!(!model.busy);
    assert!(model.error.is_none());
    Ok(())
}

fn copy_event(shell: &Shell, intent: TransferIntent) -> Event {
    Event::Copy {
        keys: shell.source.assets.iter().map(|a| a.key.clone()).collect(),
        intent,
        id: "receipt".into(),
        now: 10.0,
    }
}
fn move_event() -> Event {
    Event::CompleteMove {
        id: "receipt".into(),
        workspace: "work".into(),
    }
}

fn restored_upload(shell: &Shell) -> Result<TestCore, String> {
    let state = shell.journal.as_ref().ok_or("no saved upload journal")?;
    let raw = serde_json::to_value(state).map_err(|e| e.to_string())?;
    let restored = suwop_core::app::CatalogFixture::try_from(raw)?;
    let catalog = shell.catalog.clone().ok_or("catalog")?;
    catalog.recover_open().map_err(|e| e.to_string())?;
    Ok(TestCore::resume(
        TestApp,
        suwop_core::app::TestLibrary {
            state: restored,
            model: suwop_core::app::Model {
                session: Some(test_session("immich")),
                ready: true,
                ..suwop_core::app::Model::with_catalog(catalog)
            },
        },
    ))
}

fn retry_copy_event(shell: &Shell) -> Event {
    Event::Copy {
        keys: shell.source.assets.iter().map(|a| a.key.clone()).collect(),
        intent: TransferIntent::Move,
        id: "retry-receipt".into(),
        now: 30.0,
    }
}

#[test]
fn created_ids_survive_failed_cancelled_and_expired_reads_and_resume_after_restart()
-> Result<(), String> {
    for fault in [UploadFault::Read, UploadFault::Wait, UploadFault::Expired] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = fault;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        assert!(first.view().error.is_some());
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
        let pending = first.view().state.pending_uploads;
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].key.asset_id, ID);
        assert_eq!(
            pending[0].phase,
            suwop_core::immich::UploadPhase::MetadataPending
        );
        assert_ne!(first.receipt("receipt")?.move_blockers(), [] as [String; 0]);
        let restored = restored_upload(&shell)?;
        shell.upload_fault = UploadFault::None;
        shell.run(&restored, retry_copy_event(&shell))?;
        assert!(
            restored.view().error.is_none(),
            "{:?}",
            restored.view().error
        );
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 1, 0)
        );
        assert!(shell.order.contains(&"confirm-upload"));
        assert!(restored.view().state.pending_uploads.is_empty());
        assert_eq!(
            restored.receipt("retry-receipt")?.phase,
            TransferPhase::Copied
        );
    }
    Ok(())
}

#[test]
fn resume_confirmation_cancel_or_loss_never_reuploads_or_updates_metadata() -> Result<(), String> {
    for confirmation in [Some(false), None] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = UploadFault::Read;
        shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
        let restored = restored_upload(&shell)?;
        shell.upload_fault = UploadFault::None;
        shell.confirm = confirmation;
        shell.run(&restored, retry_copy_event(&shell))?;
        assert!(restored.view().error.is_some());
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
        assert_eq!(
            restored.view().state.pending_uploads[0].phase,
            suwop_core::immich::UploadPhase::MetadataPending
        );
    }
    Ok(())
}

#[test]
fn a_lost_put_response_is_recovered_by_reads_only_if_values_already_match() -> Result<(), String> {
    for fault in [UploadFault::PutLostApplied, UploadFault::PutLostUnapplied] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = fault;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        assert_eq!(
            first.view().state.pending_uploads[0].phase,
            suwop_core::immich::UploadPhase::MetadataStarted
        );
        let restored = restored_upload(&shell)?;
        shell.upload_fault = UploadFault::None;
        shell.run(&restored, retry_copy_event(&shell))?;
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 1, 0)
        );
        assert!(!shell.order.contains(&"confirm-upload"));
        if matches!(fault, UploadFault::PutLostApplied) {
            assert!(restored.view().error.is_none());
            assert!(restored.view().state.pending_uploads.is_empty());
        } else {
            assert!(restored.view().error.is_some());
            assert_eq!(
                restored.view().state.pending_uploads[0].phase,
                suwop_core::immich::UploadPhase::MetadataStarted
            );
        }
    }
    Ok(())
}

#[test]
fn resume_rechecks_downloaded_bytes_and_confirmation_revision_before_put() -> Result<(), String> {
    for changed_during_confirmation in [false, true] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = UploadFault::Read;
        shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
        let restored = restored_upload(&shell)?;
        shell.upload_fault = if changed_during_confirmation {
            UploadFault::ConfirmChanged
        } else {
            UploadFault::None
        };
        shell.target_changed = !changed_during_confirmation;
        shell.run(&restored, retry_copy_event(&shell))?;
        assert!(restored.view().error.is_some());
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
        assert_eq!(
            shell.order.contains(&"confirm-upload"),
            changed_during_confirmation
        );
        assert_eq!(
            restored.view().state.pending_uploads[0].phase,
            suwop_core::immich::UploadPhase::MetadataPending
        );
    }
    Ok(())
}

#[test]
fn upload_journal_failure_prevents_metadata_writes() -> Result<(), String> {
    for fault in [UploadFault::CreatedJournal, UploadFault::StartedJournal] {
        let mut shell = Shell::new();
        shell.upload_fault = fault;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        assert!(first.view().error.is_some());
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
    }
    Ok(())
}

#[test]
fn upload_intent_is_durable_before_post_and_can_reconcile_a_lost_created_id() -> Result<(), String>
{
    for fault in [UploadFault::CreatedJournal, UploadFault::PostLost] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = fault;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        assert!(first.view().error.is_some());
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
        let state = shell.journal.as_ref().ok_or("no durable intent")?;
        assert_eq!(state.upload_intents.len(), 1);
        assert!(state.pending_uploads.is_empty());
        assert_eq!(first.view().state.upload_intents.len(), 1);
        assert!(first.view().state.pending_uploads.is_empty());
        let restored = restored_upload(&shell)?;
        shell.upload_fault = UploadFault::None;
        shell.run(&restored, retry_copy_event(&shell))?;
        assert!(
            restored.view().error.is_none(),
            "{:?}",
            restored.view().error
        );
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 1, 0)
        );
        assert!(shell.order.contains(&"confirm-upload"));
        assert!(restored.view().state.upload_intents.is_empty());
        assert!(restored.view().state.pending_uploads.is_empty());
        assert_eq!(
            restored.receipt("retry-receipt")?.phase,
            TransferPhase::Copied
        );
    }
    Ok(())
}

#[test]
fn failed_intent_save_never_issues_post_or_leaks_into_an_unrelated_save() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.upload_fault = UploadFault::IntentJournal;
    let first = core();
    shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
    assert!(first.view().error.is_some());
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (0, 0, 0)
    );
    assert!(first.view().state.upload_intents.is_empty());
    shell.upload_fault = UploadFault::None;
    shell.run(
        &first,
        Event::Refresh {
            permission: false,
            now: 30.0,
            time_zone: None,
        },
    )?;
    assert!(
        first
            .catalog
            .read(|tx| tx.journal_page::<suwop_core::immich::UploadIntent>(None, 1))
            .map_err(|e| e.to_string())?
            .is_empty()
    );
    Ok(())
}

#[test]
fn unknown_post_never_retries_and_unrelated_duplicate_never_grants_metadata_ownership()
-> Result<(), String> {
    for response in [
        json!({"results":[]}),
        json!({"results":[{"id":"33333333-3333-4333-8333-333333333333","action":"accept"}]}),
        json!({"results":[{"id":"wrong","action":"reject","reason":"duplicate","assetId":ID,"isTrashed":false}]}),
        json!({"results":[{"id":"33333333-3333-4333-8333-333333333333","action":"reject","reason":"duplicate","assetId":ID,"isTrashed":true}]}),
        Value::Null,
    ] {
        let mut shell = Shell::new();
        shell.upload_fault = UploadFault::PostLost;
        shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
        let restored = restored_upload(&shell)?;
        shell.upload_fault = UploadFault::None;
        shell.reconciliation = if response.is_null() {
            shell.uploaded_marker = json!({"version":1,"token":"another-operation"});
            None
        } else {
            Some(response)
        };
        shell.run(&restored, retry_copy_event(&shell))?;
        assert!(restored.view().error.is_some());
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
        assert!(!shell.order.contains(&"confirm-upload"));
        assert_eq!(restored.view().state.upload_intents.len(), 1);
    }
    Ok(())
}

#[test]
fn forgetting_unknown_upload_is_local_only_and_cancel_or_save_failure_retains_it()
-> Result<(), String> {
    for confirmation in [Some(true), Some(false), None] {
        let mut shell = Shell::new();
        shell.upload_fault = UploadFault::PostLost;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        let before = serde_json::to_value(first.view().state).map_err(|e| e.to_string())?;
        let receipt = first.receipt("receipt")?;
        let intent = first.view().state.upload_intents[0].clone();
        shell.confirm = confirmation;
        let http = shell.http_requests;
        shell.order.clear();
        shell.run(
            &first,
            Event::ForgetUploadIntent {
                scope: intent.scope,
                token: intent.token,
            },
        )?;
        assert_eq!(shell.http_requests, http);
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
        let after = serde_json::to_value(first.view().state).map_err(|e| e.to_string())?;
        assert_eq!(receipt, first.receipt("receipt")?);
        assert_eq!(before["snapshots"], after["snapshots"]);
        assert_eq!(
            after["uploadIntents"]
                .as_array()
                .ok_or("no intents")?
                .is_empty(),
            confirmation == Some(true)
        );
    }
    Ok(())
}

#[test]
fn failed_pre_put_save_keeps_pending_phase_through_refresh_and_explicit_retry() -> Result<(), String>
{
    for restart in [false, true] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = UploadFault::StartedJournal;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        assert!(first.view().error.is_some());
        assert_eq!(shell.metadata_writes, 0);
        assert_eq!(
            first.view().state.pending_uploads[0].phase,
            suwop_core::immich::UploadPhase::MetadataPending
        );
        shell.upload_fault = UploadFault::None;
        // An unrelated successful persistence must keep the unsent phase.
        shell.run(
            &first,
            Event::Refresh {
                permission: true,
                now: 25.0,
                time_zone: None,
            },
        )?;
        assert!(first.view().error.is_none(), "{:?}", first.view().error);
        assert_eq!(
            shell.journal.as_ref().ok_or("no journal")?.pending_uploads[0].phase,
            suwop_core::immich::UploadPhase::MetadataPending
        );
        let current = if restart {
            restored_upload(&shell)?
        } else {
            first
        };
        shell.run(&current, retry_copy_event(&shell))?;
        assert!(current.view().error.is_none(), "{:?}", current.view().error);
        assert!(current.view().state.pending_uploads.is_empty());
        assert!(shell.order.contains(&"confirm-upload"));
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 1, 0)
        );
    }
    Ok(())
}

#[test]
fn created_and_resumed_uploads_verify_the_filename_actually_sent() -> Result<(), String> {
    for (name, sent) in [
        ("folder/photo.jpg", "photo.jpg"),
        ("photo\\name.jpg", "photo_name.jpg"),
        ("photo\"name.jpg", "photo_name.jpg"),
        ("photo\r\nname.jpg", "photo__name.jpg"),
        ("", "original"),
        ("folder/", "original"),
    ] {
        for resume in [false, true] {
            let mut shell = Shell::new();
            shell.source.assets[0].name = name.into();
            shell.source.assets[0].resources[0].name = name.into();
            shell.source.files[0].resource.name = name.into();
            shell.source.assets[0].captured_at = Some(20.0);
            if resume {
                shell.upload_fault = UploadFault::Read;
            }
            let first = core();
            shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
            let current = if resume {
                assert!(first.view().error.is_some());
                shell.upload_fault = UploadFault::None;
                let restored = restored_upload(&shell)?;
                shell.run(&restored, retry_copy_event(&shell))?;
                restored
            } else {
                first
            };
            assert!(current.view().error.is_none(), "{:?}", current.view().error);
            assert_eq!(shell.uploaded_name, sent);
            assert_eq!(shell.source.files[0].resource.name, name);
            assert!(current.view().state.pending_uploads.is_empty());
            assert_eq!(
                (shell.writes, shell.metadata_writes, shell.deleted),
                (1, 1, 0)
            );
        }
    }
    Ok(())
}

#[test]
fn source_changes_cannot_reuse_the_pending_upload_to_mutate_a_duplicate() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.source.assets[0].captured_at = Some(20.0);
    shell.upload_fault = UploadFault::Read;
    shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
    let restored = restored_upload(&shell)?;
    shell.source.assets[0].revision = "another-edit".into();
    shell.upload_fault = UploadFault::Duplicate;
    shell.run(&restored, retry_copy_event(&shell))?;
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (2, 0, 0)
    );
    assert!(!shell.order.contains(&"confirm-upload"));
    assert_eq!(restored.view().state.pending_uploads.len(), 1);
    assert_eq!(
        restored.view().state.pending_uploads[0].source.revision,
        "1"
    );
    Ok(())
}

#[test]
fn favorite_updates_the_native_library_and_persists_without_deleting() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 10.0,
            time_zone: None,
        },
    )?;
    let keys = shell.source.assets.iter().map(|a| a.key.clone()).collect();
    shell.run(
        &core,
        Event::SetFavorite {
            keys,
            value: true,
            expected_apple: shell.source.assets.iter().map(Into::into).collect(),
        },
    )?;
    assert!(core.view().error.is_none());
    assert!(shell.source.assets[0].is_favorite);
    assert!(core.view().photos[0].assets[0].is_favorite);
    assert_eq!(core.view().browser.favorites, 1);
    let saved = core
        .catalog
        .read(|tx| tx.asset(&shell.source.assets[0].key))
        .map_err(|e| e.to_string())?;
    assert!(saved.is_some_and(|a| a.is_favorite));
    assert_eq!(shell.deleted, 0);
    Ok(())
}

#[test]
fn pending_apple_authorization_keeps_saved_records_and_refreshes_remote() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.apple_scan = Some(Ok(Value::Null));
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 10.0,
            time_zone: None,
        },
    )?;
    let view = core.view();
    assert_eq!(view.error, None);
    let apple = view
        .state
        .snapshots
        .iter()
        .find(|s| s.provider == Provider::Apple)
        .ok_or("missing Apple snapshot")?;
    for asset in &shell.source.assets {
        assert_eq!(
            core.catalog
                .read(|tx| tx.asset(&asset.key))
                .map_err(|e| e.to_string())?
                .as_ref(),
            Some(asset)
        );
    }
    assert_eq!(apple.access, ScanAccess::Unavailable);
    assert!(
        !view
            .ordinary_content_keys
            .contains(&shell.source.assets[0].key)
    );
    assert!(
        view.state
            .snapshots
            .iter()
            .any(|s| s.provider == Provider::Immich && s.access == ScanAccess::Full)
    );
    assert!(shell.http_requests > 0);

    shell.apple_scan = Some(Err("permission denied".into()));
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 11.0,
            time_zone: None,
        },
    )?;
    assert_eq!(core.view().error.as_deref(), Some("permission denied"));

    shell.apple_scan = None;
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 12.0,
            time_zone: None,
        },
    )?;
    assert_eq!(core.view().error, None);
    assert!(
        core.view()
            .ordinary_content_keys
            .contains(&shell.source.assets[0].key)
    );
    Ok(())
}

fn resolve_scan(
    core: &TestCore,
    effects: &mut [Effect],
    value: Value,
) -> Result<Vec<Effect>, String> {
    let [Effect::Io(request)] = effects else {
        return Err("missing scan effect".into());
    };
    core.resolve(
        request,
        ShellResponse {
            value: Some(value),
            error: None,
        },
    )
    .map_err(|e| e.to_string())
}

#[cfg(feature = "apple-history")]
fn interrupt_limited_scan(
    core: &TestCore,
    shell: &mut Shell,
    open: &mut [Effect],
) -> Result<(), String> {
    let [Effect::Io(request)] = open else {
        return Err("missing fallback".into());
    };
    let mut limited = shell.handle(request.operation.clone())?;
    limited["access"] = json!("limited");
    limited["scan"] = json!("partial");
    let mut page = resolve_scan(core, open, limited)?;
    core.process_event(Event::AppleChanged);
    let close = resolve_scan(core, &mut page, json!({"assets":[],"done":true}))?;
    shell.drain(core, close)?;
    assert!(
        core.catalog
            .read(|tx| tx.apple_change_token("apple"))
            .map_err(|e| e.to_string())?
            .is_none()
    );
    Ok(())
}

#[test]
fn apple_history_request_matches_swift_photo_effect() -> Result<(), serde_json::Error> {
    let request = ShellOperation::AppleChanges {
        scope: "apple".into(),
        since: "token".into(),
        max_changes: 10_000,
    };
    assert_eq!(
        serde_json::to_value(request)?,
        json!({
            "type": "appleChanges",
            "data": {"scope": "apple", "since": "token", "maxChanges": 10_000}
        })
    );
    Ok(())
}

#[cfg(feature = "apple-history")]
#[test]
fn apple_history_signal_keeps_verified_rows_until_fallback_or_revocation() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    let refresh = || Event::Refresh {
        permission: false,
        now: 10.0,
        time_zone: None,
    };
    let key = shell.source.assets[0].key.clone();
    let signal = || {
        serde_json::from_value::<Event>(json!({"type":"appleHistoryChanged"}))
            .map_err(|e| e.to_string())
    };
    let visible = || core.view().ordinary_content_keys.contains(&key);
    let mut open = core.process_event(refresh());
    let [Effect::Io(request)] = open.as_slice() else {
        return Err("missing open".into());
    };
    let mut listing = shell.handle(request.operation.clone())?;
    listing["token"] = json!("start");
    shell.drain(&core, resolve_scan(&core, &mut open, listing.clone())?)?;
    assert!(visible());
    for _ in 0..2 {
        let mut check = core.process_event(signal()?);
        assert!(visible());
        assert!(resolve_scan(&core, &mut check, json!({"type":"unchanged"}))?.is_empty());
    }
    let mut effects = core.process_event(refresh());
    let mut page = resolve_scan(
        &core,
        &mut effects,
        json!({"type":"delta","scan":"d","token":"after"}),
    )?;
    assert!(visible());
    let mut close = resolve_scan(
        &core,
        &mut page,
        json!({"assets":[],"absent":[],"done":true}),
    )?;
    assert!(visible());
    core.process_event(signal()?);
    assert!(
        visible(),
        "a signal before close must not revoke the gallery"
    );
    assert!(core.process_event(signal()?).is_empty());
    let (mut check, remote): (Vec<_>, Vec<_>) = resolve_scan(&core, &mut close, Value::Null)?
        .into_iter().partition(|effect| matches!(effect, Effect::Io(r) if matches!(r.operation, ShellOperation::AppleChanges { .. })));
    assert_eq!(check.len(), 1);
    assert!(!remote.is_empty());
    assert!(resolve_scan(&core, &mut check, json!({"type":"unchanged"}))?.is_empty());
    // Keep Immich suspended for the entire independent observer round trip.
    let mut effects = core.process_event(signal()?);
    assert!(visible());
    let mut next = resolve_scan(
        &core,
        &mut effects,
        json!({"type":"delta","scan":"d2","token":"after2"}),
    )?;
    let mut close = resolve_scan(
        &core,
        &mut next,
        json!({"assets":[],"absent":[key.asset_id],"done":true}),
    )?;
    assert!(resolve_scan(&core, &mut close, Value::Null)?.is_empty());
    assert!(
        !visible(),
        "hidden asset must disappear before Immich returns"
    );
    let mut effects = core.process_event(signal()?);
    let mut next = resolve_scan(
        &core,
        &mut effects,
        json!({"type":"delta","scan":"d3","token":"after3"}),
    )?;
    let mut close = resolve_scan(
        &core,
        &mut next,
        json!({"assets":shell.source.assets,"done":true}),
    )?;
    assert!(resolve_scan(&core, &mut close, Value::Null)?.is_empty());
    assert!(visible(), "unhide must also complete before Immich returns");
    shell.drain(&core, remote)?;
    assert!(visible());
    let mut effects = core.process_event(signal()?);
    let mut fallback = resolve_scan(&core, &mut effects, json!({"type":"fullRequired"}))?;
    assert!(
        !visible(),
        "fallback must revoke before asking for any native rows"
    );
    let next = resolve_scan(&core, &mut fallback, listing)?;
    shell.drain(&core, next)?;
    assert!(visible());
    core.process_event(Event::AppleChanged);
    assert!(!visible());
    core.process_event(signal()?);
    assert!(!visible());
    Ok(())
}

#[cfg(feature = "apple-history")]
#[test]
fn apple_history_fast_path_only_commits_after_close() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    let refresh = || Event::Refresh {
        permission: false,
        now: 10.0,
        time_zone: None,
    };
    let key = shell.source.assets[0].key.clone();
    let token = || {
        core.catalog
            .read(|tx| tx.apple_change_token("apple"))
            .map_err(|e| e.to_string())?
            .map(|t| t.0)
            .ok_or_else(|| "missing token".to_owned())
    };
    let mut open = core.process_event(refresh());
    let [Effect::Io(request)] = open.as_slice() else {
        return Err("missing open".into());
    };
    let mut listing = shell.handle(request.operation.clone())?;
    listing["token"] = json!("start");
    shell.drain(&core, resolve_scan(&core, &mut open, listing)?)?;
    assert_eq!(token()?, b"start");
    for mode in ["unchanged", "cancel", "fault", "delta", "fallback"] {
        core.process_event(Event::AppleChanged);
        assert!(!core.view().ordinary_content_keys.contains(&key));
        let mut effects = core.process_event(refresh());
        assert!(
            matches!(effects.as_slice(), [Effect::Io(req)] if matches!(&req.operation,
            ShellOperation::AppleChanges{since,max_changes:10_000,..}
            if since == if mode == "fallback" {"after"} else {"start"}))
        );
        if mode == "fallback" {
            let mut next = resolve_scan(&core, &mut effects, json!({"type":"fullRequired"}))?;
            assert!(
                matches!(next.as_slice(), [Effect::Io(req)] if matches!(req.operation, ShellOperation::AppleScanOpen{..}))
            );
            interrupt_limited_scan(&core, &mut shell, &mut next)?;
            let next = core.process_event(refresh());
            assert!(
                matches!(next.as_slice(), [Effect::Io(req)] if matches!(req.operation, ShellOperation::AppleScanOpen{..}))
            );
            shell.drain(&core, next)?;
            assert!(core.view().ordinary_content_keys.contains(&key));
            continue;
        }
        if mode == "unchanged" {
            let next = resolve_scan(&core, &mut effects, json!({"type":"unchanged"}))?;
            assert!(core.view().ordinary_content_keys.contains(&key));
            shell.drain(&core, next)?;
            continue;
        }
        let mut next = resolve_scan(
            &core,
            &mut effects,
            json!({"type":"delta","scan":"d","token":"after"}),
        )?;
        assert!(
            matches!(next.as_slice(), [Effect::Io(req)] if matches!(req.operation, ShellOperation::AppleScanNext{..}))
        );
        let mut added = shell.source.assets[0].clone();
        added.key.asset_id = "changed".into();
        let mut close = resolve_scan(
            &core,
            &mut next,
            json!({"assets":[added],"absent":[key.asset_id],"done":true}),
        )?;
        assert!(
            !core
                .catalog
                .read(|tx| tx.can_present(&added.key, false))
                .map_err(|e| e.to_string())?
        );
        assert_eq!(token()?, b"start");
        assert!(
            matches!(close.as_slice(), [Effect::Io(req)] if matches!(req.operation, ShellOperation::AppleScanClose{..}))
        );
        if mode == "cancel" {
            core.process_event(Event::AppleChanged);
        } else if mode == "fault" {
            core.catalog
                .fail_commit(1, suwop_repository::StoreError::Storage.into())
                .map_err(|e| e.to_string())?;
        }
        shell.drain(&core, resolve_scan(&core, &mut close, Value::Null)?)?;
        assert_eq!(token()?, if mode == "delta" { b"after" } else { b"start" });
        assert!(!core.view().ordinary_content_keys.contains(&key));
    }
    Ok(())
}

#[test]
fn apple_stream_rejects_oversize_and_non_progressing_batches() -> Result<(), String> {
    for oversized in [false, true] {
        let core = core();
        let mut shell = Shell::new();
        let mut open = core.process_event(Event::Refresh {
            permission: false,
            now: 10.0,
            time_zone: None,
        });
        let [Effect::Io(request)] = open.as_slice() else {
            return Err("missing open".into());
        };
        let mut listing = shell.handle(request.operation.clone())?;
        listing["scan"] = json!("s");
        let mut next = resolve_scan(&core, &mut open, listing)?;
        let assets = vec![shell.source.assets[0].clone(); if oversized { 257 } else { 0 }];
        let mut close = resolve_scan(&core, &mut next, json!({"assets":assets,"done":oversized}))?;
        assert!(
            matches!(close.as_slice(), [Effect::Io(req)] if matches!(req.operation, ShellOperation::AppleScanClose{..}))
        );
        shell.drain(&core, resolve_scan(&core, &mut close, Value::Null)?)?;
        assert!(
            !core
                .view()
                .ordinary_content_keys
                .contains(&shell.source.assets[0].key)
        );
    }
    Ok(())
}

#[test]
fn apple_stream_shows_seen_assets_and_closes_before_granting_access() -> Result<(), String> {
    for (changed, failure) in [
        (false, None),
        (false, Some(ShellFailure::Failed("scan failure".into()))),
        (false, Some(ShellFailure::Cancelled)),
        (true, None),
    ] {
        let core = core();
        let mut shell = Shell::new();
        let saved = shell.source.assets[0].clone();
        assert!(core.process_event(Event::AppleChanged).is_empty());
        assert!(core.view().photos.is_empty());
        let mut effects = core.process_event(Event::Refresh {
            permission: false,
            now: 10.0,
            time_zone: None,
        });
        let [Effect::Io(scan)] = effects.as_mut_slice() else {
            return Err("missing Apple preview scan".into());
        };
        shell.source.assets[0].revision = "preview".into();
        let mut preview = shell.handle(scan.operation.clone())?;
        preview["scan"] = json!("cursor");
        let mut next = resolve_scan(&core, &mut effects, preview)?;
        let [Effect::Io(full)] = next.as_mut_slice() else {
            return Err("missing full Apple scan".into());
        };
        assert!(matches!(
            full.operation,
            ShellOperation::AppleScanNext { limit: 256, .. }
        ));
        let view = core.view();
        assert!(view.apple_scan_active);
        assert!(!view.can_transfer);
        assert!(view.ordinary_content_keys.contains(&saved.key));

        assert_eq!(view.photos[0].assets[0].revision, "preview");
        assert!(shell.journal.is_none());
        assert!(
            core.process_event(Event::SetFavorite {
                keys: vec![saved.key.clone()],
                value: true,
                expected_apple: vec![(&saved).into()]
            })
            .is_empty()
        );

        if changed {
            assert!(core.process_event(Event::AppleChanged).is_empty());
            assert!(!core.view().ordinary_content_keys.contains(&saved.key));
        }

        let response = ShellResponse {
            value: if failure.is_none() {
                Some(json!({"assets":[],"done":true}))
            } else {
                None
            },
            error: failure.clone(),
        };
        let mut closing = core.resolve(full, response).map_err(|e| e.to_string())?;
        let [Effect::Io(close)] = closing.as_mut_slice() else {
            return Err("missing close".into());
        };
        assert!(
            matches!(&close.operation, ShellOperation::AppleScanClose{scan,..} if scan=="cursor")
        );
        assert!(!core.view().can_transfer);
        let next = resolve_scan(&core, &mut closing, Value::Null)?;
        assert!(!core.view().apple_scan_active);
        assert!(
            matches!(next.as_slice(), [Effect::Io(request), ..] if matches!(request.operation, ShellOperation::Http(_)))
        );
        if !changed && failure.is_none() {
            assert_eq!(core.view().photos[0].assets[0].revision, "preview");
        } else {
            assert!(!core.view().ordinary_content_keys.contains(&saved.key));
        }
        shell.drain(&core, next)?;
        let current = core.view();
        if changed {
            assert!(current.error.is_none(), "{:?}", current.error);
        } else if failure.is_some() {
            assert!(current.error.is_some());
        }
        let persisted = current
            .state
            .snapshots
            .iter()
            .find(|s| s.provider == Provider::Apple)
            .ok_or("missing Apple snapshot")?;
        let asset = core.asset(&saved.key)?;
        if !changed && failure.is_none() {
            assert!(core.view().can_transfer);
            assert_eq!(persisted.access, ScanAccess::Full);
            assert_eq!(asset.revision, "preview");
        } else {
            assert!(!core.view().ordinary_content_keys.contains(&saved.key));
            assert_eq!(persisted.access, ScanAccess::Unavailable);
        }
    }
    Ok(())
}

#[test]
fn single_page_scan_or_open_failure_do_not_retry() -> Result<(), String> {
    for failure in [Some("preview failure"), Some("cancelled"), None] {
        let core = core();
        let mut shell = Shell::new();
        assert!(core.process_event(Event::AppleChanged).is_empty());
        let mut effects = core.process_event(Event::Refresh {
            permission: true,
            now: 10.0,
            time_zone: None,
        });
        let [Effect::Io(preview)] = effects.as_mut_slice() else {
            return Err("missing Apple preview scan".into());
        };
        assert!(matches!(
            preview.operation,
            ShellOperation::AppleScanOpen {
                permission: true,
                limit: 256,
                ..
            }
        ));
        let response = if let Some(message) = failure {
            ShellResponse {
                value: None,
                error: Some(message.into()),
            }
        } else {
            ShellResponse {
                value: Some(shell.handle(preview.operation.clone())?),
                error: None,
            }
        };
        let next = core
            .resolve(preview, response)
            .map_err(|error| error.to_string())?;
        assert!(!core.view().apple_scan_active);
        assert!(!next.iter().any(|effect| matches!(effect, Effect::Io(io) if matches!(io.operation, ShellOperation::AppleScanOpen{..}))));
        shell.drain(&core, next)?;
        assert_eq!(
            core.view()
                .ordinary_content_keys
                .contains(&shell.source.assets[0].key),
            failure.is_none()
        );
    }
    Ok(())
}

#[test]
fn favorite_checks_all_scopes_before_any_mutation() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 10.0,
            time_zone: None,
        },
    )?;
    let mut missing = shell.source.assets[0].key.clone();
    missing.scope = "another-library".into();
    shell.run(
        &core,
        Event::SetFavorite {
            keys: vec![shell.source.assets[0].key.clone(), missing],
            value: true,
            expected_apple: vec![(&shell.source.assets[0]).into()],
        },
    )?;
    assert!(core.view().error.is_some());
    assert!(!shell.source.assets[0].is_favorite);
    assert_eq!(shell.deleted, 0);
    Ok(())
}
#[test]
fn copy_then_complete_move_is_rejected_without_any_delete() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.run(&core, copy_event(&shell, TransferIntent::Copy))?;
    assert!(core.view().error.is_none());
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.deleted, 0);
    Ok(())
}
#[test]
fn move_reverifies_and_persists_before_deleting() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    assert_eq!(shell.deleted, 0);
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_none());
    assert_eq!(shell.deleted, 1);
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Moved);
    Ok(())
}
#[test]
fn invented_capture_date_blocks_move_without_deleting_the_original() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.source.assets[0].captured_at = None;
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    assert!(core.view().error.is_some());
    shell.run(&core, move_event())?;
    assert_eq!(shell.deleted, 0);
    assert!(core.view().error.is_some());
    Ok(())
}
#[test]
fn journal_failure_before_import_or_trash_stops_remote_mutation() -> Result<(), String> {
    for phase in [TransferPhase::Copying, TransferPhase::DeletingSource] {
        let core = core();
        let mut shell = Shell::new();
        if phase == TransferPhase::Copying {
            core.catalog
                .fail_commit(1, suwop_repository::StoreError::Storage.into())
                .map_err(|e| e.to_string())?;
        }
        shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
        if phase == TransferPhase::Copying {
            assert_eq!(shell.writes, 0);
        } else {
            core.catalog
                .fail_commit(1, suwop_repository::StoreError::Storage.into())
                .map_err(|e| e.to_string())?;
            shell.run(&core, move_event())?;
        }
        assert_eq!(shell.deleted, 0);
        assert!(core.view().error.is_some());
    }
    Ok(())
}
fn copy_with_id(shell: &Shell, intent: TransferIntent, id: &str) -> Event {
    Event::Copy {
        keys: shell.source.assets.iter().map(|a| a.key.clone()).collect(),
        intent,
        id: id.into(),
        now: 10.0,
    }
}

/// Two distinct Copied Move receipts of one source; the first deletion's
/// outcome is lost.
fn second_move_after_unknown_deletion(shell: &mut Shell) -> Result<TestCore, String> {
    let core = core();
    for id in ["receipt", "receipt-2"] {
        let event = copy_with_id(shell, TransferIntent::Move, id);
        shell.run(&core, event)?;
    }
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    let phases: Vec<_> = vec![
        core.receipt("receipt")?.phase,
        core.receipt("receipt-2")?.phase,
    ];
    assert_eq!(phases, [TransferPhase::Copied, TransferPhase::Copied]);
    shell.uncertain_delete = true;
    shell.run(&core, move_event())?;
    shell.uncertain_delete = false;
    assert_eq!(shell.deleted, 1);
    Ok(core)
}

fn complete_second_move() -> Event {
    Event::CompleteMove {
        id: "receipt-2".into(),
        workspace: "work-2".into(),
    }
}

#[test]
fn another_receipt_never_retries_an_unknown_deletion_of_the_same_source() -> Result<(), String> {
    for reload in [false, true] {
        let mut shell = Shell::new();
        let first = second_move_after_unknown_deletion(&mut shell)?;
        let core = if reload {
            restored_upload(&shell)?
        } else {
            first
        };
        let (order, requests) = (shell.order.len(), shell.http_requests);
        shell.run(&core, complete_second_move())?;
        assert!(core.view().error.is_some());
        // Rejected before any export, save or deletion.
        assert_eq!((shell.order.len(), shell.http_requests), (order, requests));
        assert_eq!(shell.deleted, 1);
        let phases: Vec<_> = vec![
            core.receipt("receipt")?.phase,
            core.receipt("receipt-2")?.phase,
        ];
        assert_eq!(
            phases,
            [TransferPhase::DeletionUncertain, TransferPhase::Copied]
        );
    }
    Ok(())
}

#[test]
fn a_source_with_an_unknown_deletion_can_be_copied_but_not_moved_again() -> Result<(), String> {
    let mut shell = Shell::new();
    let core = second_move_after_unknown_deletion(&mut shell)?;
    let (order, writes) = (shell.order.len(), shell.writes);
    shell.run(
        &core,
        copy_with_id(&shell, TransferIntent::Move, "receipt-3"),
    )?;
    assert!(core.view().error.is_some());
    assert_eq!((shell.order.len(), shell.writes), (order, writes));
    assert!(
        core.catalog
            .read(|tx| tx.receipt("receipt-3"))
            .map_err(|e| e.to_string())?
            .is_none()
    );
    shell.run(
        &core,
        copy_with_id(&shell, TransferIntent::Copy, "receipt-4"),
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_eq!(shell.writes, writes + 1);
    assert_eq!(shell.deleted, 1);
    Ok(())
}

#[test]
fn uncertain_delete_can_never_be_retried() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    shell.uncertain_delete = true;
    shell.run(&core, move_event())?;
    assert_eq!(
        core.receipt("receipt")?.phase,
        TransferPhase::DeletionUncertain
    );
    shell.run(&core, move_event())?;
    assert_eq!(shell.deleted, 1);
    Ok(())
}
#[test]
fn changed_destination_blocks_move() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    shell.target_changed = true;
    shell.run(&core, move_event())?;
    assert_eq!(shell.deleted, 0);
    assert!(core.view().error.is_some());
    Ok(())
}
#[test]
fn adjusted_gps_is_sent_to_immich_and_reverified() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.source.assets[0].latitude = Some(35.0);
    shell.source.assets[0].longitude = Some(139.0);
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    assert_eq!(shell.location, Some((35.0, 139.0)));
    assert!(core.view().error.is_none());
    shell.location = Some((36.0, 140.0));
    shell.run(&core, move_event())?;
    assert_eq!(shell.deleted, 0);
    Ok(())
}
#[test]
fn schema_migration_preserves_dates_and_disables_legacy_deletion() -> Result<(), String> {
    let state = suwop_core::app::CatalogFixture::try_from(
        json!({"schemaVersion":1,"appleScope":"old","connection":null,"snapshots":[],"receipts":[]}),
    )?;
    assert_eq!(
        state.schema_version,
        suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION
    );
    assert_eq!(state.apple_scope, "old");
    assert!(suwop_core::app::CatalogFixture::try_from(json!({"schemaVersion":99})).is_err());
    Ok(())
}

#[test]
fn a_created_response_with_wrong_original_identity_cannot_authorize_metadata() -> Result<(), String>
{
    let mut shell = Shell::new();
    shell.upload_fault = UploadFault::WrongIdentity;
    let first = core();
    shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
    assert!(first.view().error.is_some());
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 0, 0)
    );
    assert_eq!(
        first.view().state.pending_uploads[0].phase,
        suwop_core::immich::UploadPhase::MetadataPending
    );
    Ok(())
}

#[test]
fn duplicate_pending_ids_cannot_authorize_resume() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.upload_fault = UploadFault::Read;
    shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
    let state = shell.journal.clone().ok_or("no journal")?;
    let duplicate = state.pending_uploads[0].clone();
    assert!(
        shell
            .catalog
            .as_ref()
            .ok_or("catalog")?
            .persist_result(&duplicate, None)
            .is_err()
    );
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 0, 0)
    );
    assert!(!shell.order.contains(&"confirm-upload"));
    Ok(())
}

#[test]
fn unresolved_trash_fences_metadata_resume_on_an_existing_copy() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.upload_fault = UploadFault::Read;
    shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
    let mut state = shell.journal.clone().ok_or("no journal")?;
    let upload = state
        .pending_uploads
        .first()
        .ok_or("no upload record")?
        .clone();
    state.pending_trash.push(suwop_core::trash::TrashOperation {
        id: "33333333-3333-4333-8333-333333333333".into(),
        scope: upload.key.scope.clone(),
        action: suwop_core::trash::TrashAction::Trash,
        assets: vec![suwop_core::trash::TrashIdentity {
            key: upload.key.clone(),
            name: upload.source.name.clone(),
            checksum: SHA1.into(),
            media_type: "IMAGE".into(),
            created_at: "1970-01-01T00:00:10Z".into(),
            modified_at: "1970-01-01T00:00:10Z".into(),
            live_photo_video_id: None,
        }],
    });
    let restored = core_from_state(state);
    shell.upload_fault = UploadFault::None;
    shell.run(&restored, retry_copy_event(&shell))?;
    assert!(restored.view().error.is_some());
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 0, 0)
    );
    assert_eq!(restored.view().state.pending_uploads.len(), 1);
    assert_eq!(restored.view().state.pending_trash.len(), 1);
    Ok(())
}

fn pending_same_original(scope: &str, checksum: &str) -> suwop_core::trash::TrashOperation {
    suwop_core::trash::TrashOperation {
        id: "33333333-3333-4333-8333-333333333333".into(),
        scope: scope.into(),
        action: suwop_core::trash::TrashAction::Trash,
        assets: vec![suwop_core::trash::TrashIdentity {
            key: AssetKey {
                provider: Provider::Immich,
                scope: scope.into(),
                asset_id: "55555555-5555-4555-8555-555555555555".into(),
            },
            name: "other-copy.jpg".into(),
            checksum: checksum.into(),
            media_type: "IMAGE".into(),
            created_at: "1970-01-01T00:00:10Z".into(),
            modified_at: "1970-01-01T00:00:10Z".into(),
            live_photo_video_id: None,
        }],
    }
}

#[test]
fn pending_same_original_fences_new_apple_copy_and_move_before_any_journal_or_upload()
-> Result<(), String> {
    for intent in [TransferIntent::Copy, TransferIntent::Move] {
        for action in [
            suwop_core::trash::TrashAction::Trash,
            suwop_core::trash::TrashAction::Restore,
        ] {
            let mut shell = Shell::new();
            let mut operation = pending_same_original("immich", SHA1);
            operation.action = action;
            let state = CatalogFixture {
                schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
                apple_scope: "apple".into(),
                pending_trash: vec![operation],
                ..CatalogFixture::default()
            };
            // No cached Apple fingerprints: the fence uses the fresh export.
            let restored = core_from_state(state);
            shell.run(&restored, copy_event(&shell, intent))?;
            let view = restored.view();
            assert!(view.error.is_some());
            assert_eq!(
                (
                    shell.writes,
                    shell.metadata_writes,
                    shell.deleted,
                    shell.http_requests
                ),
                (0, 0, 0, 0)
            );
            assert!(shell.journal.is_none());
            assert_eq!(
                restored
                    .catalog
                    .read(|tx| tx.recent_receipts(None, 1))
                    .map_err(|e| e.to_string())?,
                [] as [suwop_core::domain::TransferReceipt; 0]
            );
            assert!(view.state.upload_intents.is_empty());
            assert!(view.state.pending_uploads.is_empty());
            assert_eq!(view.state.pending_trash.len(), 1);
        }
    }
    Ok(())
}

#[test]
fn unrelated_originals_and_other_accounts_do_not_fence_transfers() -> Result<(), String> {
    for (scope, checksum) in [("immich", "2".repeat(40)), ("other-account", SHA1.into())] {
        let mut shell = Shell::new();
        let restored = core_from_state(CatalogFixture {
            schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
            apple_scope: "apple".into(),
            snapshots: vec![LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                assets: shell.source.assets.clone(),
                access: ScanAccess::Full,
                scanned_at: Some(1.0),
            }],
            pending_trash: vec![pending_same_original(scope, &checksum)],
            ..CatalogFixture::default()
        });
        shell.run(&restored, copy_event(&shell, TransferIntent::Copy))?;
        assert_eq!(restored.view().error, None);
        assert_eq!(shell.writes, 1);
        assert_eq!(shell.deleted, 0);
        assert_eq!(restored.view().state.pending_trash.len(), 1);
    }
    Ok(())
}

#[test]
fn pending_same_original_fences_completion_of_an_existing_move() -> Result<(), String> {
    let mut shell = Shell::new();
    let first = core();
    shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
    let mut state = shell.journal.clone().ok_or("no canonical journal")?;
    state
        .pending_trash
        .push(pending_same_original("immich", SHA1));
    first
        .catalog
        .write(|tx| tx.fixture_journal(&state.pending_trash[0]))
        .map_err(|e| e.to_string())?;
    let restored = TestCore::resume(
        TestApp,
        suwop_core::app::TestLibrary {
            state,
            model: suwop_core::app::Model {
                ready: true,
                session: Some(test_session("immich")),
                ..suwop_core::app::Model::with_catalog(first.catalog.clone())
            },
        },
    );
    let original_writes = (shell.writes, shell.metadata_writes, shell.http_requests);
    shell.run(&restored, move_event())?;
    assert!(restored.view().error.is_some());
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.http_requests),
        original_writes
    );
    assert_eq!(shell.deleted, 0);
    assert_eq!(restored.receipt("receipt")?.phase, TransferPhase::Copied);
    assert_eq!(restored.view().state.pending_trash.len(), 1);
    Ok(())
}

#[test]
fn a_different_destination_scope_cannot_resume_another_accounts_pending_copy() -> Result<(), String>
{
    let mut shell = Shell::new();
    shell.source.assets[0].captured_at = Some(20.0);
    shell.upload_fault = UploadFault::Read;
    shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
    let mut state = shell.journal.clone().ok_or("no journal")?;
    state.pending_uploads[0].key.scope = "another-server#another-owner".into();
    let restored = core_from_state(state);
    shell.upload_fault = UploadFault::Duplicate;
    shell.run(&restored, retry_copy_event(&shell))?;
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (2, 0, 0)
    );
    assert!(!shell.order.contains(&"confirm-upload"));
    assert_eq!(
        restored.view().state.pending_uploads[0].key.scope,
        "another-server#another-owner"
    );
    Ok(())
}

fn forget_event(core: &TestCore) -> Result<Event, String> {
    let key = core
        .view()
        .state
        .pending_uploads
        .first()
        .ok_or("no pending upload")?
        .key
        .clone();
    Ok(Event::ForgetUploadRecord { key })
}

#[test]
fn explicit_forget_retains_photos_receipts_and_never_sends_http() -> Result<(), String> {
    for fault in [UploadFault::Read, UploadFault::PutLostUnapplied] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = fault;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        let before = first.view().state;
        let receipt = first.receipt("receipt")?;
        let requests = shell.http_requests;
        shell.run(&first, forget_event(&first)?)?;
        let after = first.view().state;
        assert!(first.view().error.is_none());
        assert!(after.pending_uploads.is_empty());
        assert_eq!(shell.http_requests, requests);
        assert_eq!(receipt, first.receipt("receipt")?);
        assert_eq!(
            serde_json::to_value(before.snapshots).map_err(|e| e.to_string())?,
            serde_json::to_value(after.snapshots).map_err(|e| e.to_string())?
        );
        assert_eq!(shell.deleted, 0);
        // Only the next explicit Copy may POST again. A duplicate still cannot
        // authorize metadata writes, even after a metadataStarted record is gone.
        let writes = shell.metadata_writes;
        shell.upload_fault = UploadFault::Duplicate;
        shell.run(&first, retry_copy_event(&shell))?;
        assert_eq!(shell.writes, 2);
        assert_eq!(shell.metadata_writes, writes);
        assert_eq!(shell.deleted, 0);
    }
    Ok(())
}

#[test]
fn forget_cancel_or_lost_confirmation_preserves_the_pending_record() -> Result<(), String> {
    for confirm in [Some(false), None] {
        let mut shell = Shell::new();
        shell.upload_fault = UploadFault::Read;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        let before = first.view().state.pending_uploads;
        let requests = shell.http_requests;
        shell.confirm = confirm;
        shell.run(&first, forget_event(&first)?)?;
        assert_eq!(shell.http_requests, requests);
        assert_eq!(
            serde_json::to_value(before).map_err(|e| e.to_string())?,
            serde_json::to_value(first.view().state.pending_uploads).map_err(|e| e.to_string())?
        );
        assert_eq!(
            (shell.writes, shell.metadata_writes, shell.deleted),
            (1, 0, 0)
        );
    }
    Ok(())
}

#[test]
fn forgetting_duplicate_local_ids_does_not_clear_other_scopes() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.upload_fault = UploadFault::Read;
    shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
    let mut state = shell.journal.clone().ok_or("no journal")?;
    let mut foreign = state.pending_uploads[0].clone();
    foreign.key.scope = "another-account".into();

    state.pending_uploads.push(foreign);
    let first = core_from_state(state);
    let requests = shell.http_requests;
    shell.run(&first, forget_event(&first)?)?;
    assert_eq!(shell.http_requests, requests);
    assert_eq!(first.view().state.pending_uploads.len(), 1);
    assert_eq!(
        first.view().state.pending_uploads[0].key.scope,
        "another-account"
    );
    Ok(())
}

#[test]
fn a_failed_forget_save_restores_the_in_memory_pending_record() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.upload_fault = UploadFault::Read;
    let first = core();
    shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
    shell.upload_fault = UploadFault::ForgetJournal;
    let requests = shell.http_requests;
    shell.run(&first, forget_event(&first)?)?;
    assert!(first.view().error.is_some());
    assert_eq!(first.view().state.pending_uploads.len(), 1);
    assert_eq!(
        shell
            .journal
            .as_ref()
            .ok_or("no journal")?
            .pending_uploads
            .len(),
        1
    );
    assert_eq!(shell.http_requests, requests);
    Ok(())
}

#[test]
fn an_unknown_forget_key_never_prompts_or_touches_io() -> Result<(), String> {
    let mut shell = Shell::new();
    let first = core();
    shell.run(
        &first,
        Event::ForgetUploadRecord {
            key: AssetKey {
                provider: Provider::Immich,
                scope: "unknown".into(),
                asset_id: ID.into(),
            },
        },
    )?;
    assert!(first.view().error.is_some());
    assert_eq!(shell.http_requests, 0);
    assert!(!shell.order.contains(&"confirm-forget"));
    Ok(())
}

#[test]
fn intent_retirement_save_failure_restores_the_record() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.upload_fault = UploadFault::PostLost;
    let first = core();
    shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
    let before = first.view().state.upload_intents;
    shell.upload_fault = UploadFault::IntentForgetJournal;
    shell.run(
        &first,
        Event::ForgetUploadIntent {
            scope: before[0].scope.clone(),
            token: before[0].token.clone(),
        },
    )?;
    assert!(first.view().error.is_some());
    assert_eq!(
        serde_json::to_value(first.view().state.upload_intents).map_err(|e| e.to_string())?,
        serde_json::to_value(before).map_err(|e| e.to_string())?
    );
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 0, 0)
    );
    Ok(())
}

#[test]
fn ambiguous_or_mismatched_intents_never_authorize_a_metadata_write() -> Result<(), String> {
    for variant in 0..5 {
        let mut shell = Shell::new();
        shell.upload_fault = UploadFault::PostLost;
        shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
        let mut state = shell.journal.clone().ok_or("no state")?;
        match variant {
            0 => {
                assert!(
                    shell
                        .catalog
                        .as_ref()
                        .ok_or("db")?
                        .persist_stage(&state.upload_intents[0], None)
                        .is_err()
                );
                assert_eq!(shell.metadata_writes, 0);
                continue;
            }
            1 => state.upload_intents[0].token = "malformed".into(),
            2 => state.upload_intents[0].scope = "another-server#another-owner".into(),
            3 => shell.source.assets[0].revision = "new-source-revision".into(),
            _ => shell.uploaded_marker = Value::Null,
        }
        let restored = core_from_state(state);
        shell.upload_fault = if matches!(variant, 2 | 3) {
            UploadFault::Duplicate
        } else {
            UploadFault::None
        };
        shell.run(&restored, retry_copy_event(&shell))?;
        assert_eq!((shell.metadata_writes, shell.deleted), (0, 0));
        assert!(!shell.order.contains(&"confirm-upload"));
        assert_eq!(shell.writes, if matches!(variant, 2 | 3) { 2 } else { 1 });
    }
    Ok(())
}

#[test]
fn failed_reconciliation_promotion_rolls_back_before_metadata_or_unrelated_save()
-> Result<(), String> {
    let mut shell = Shell::new();
    shell.source.assets[0].captured_at = Some(20.0);
    shell.upload_fault = UploadFault::PostLost;
    shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
    let restored = restored_upload(&shell)?;
    shell.upload_fault = UploadFault::CreatedJournal;
    shell.run(&restored, retry_copy_event(&shell))?;
    assert!(restored.view().error.is_some());
    assert_eq!(restored.view().state.upload_intents.len(), 1);
    assert!(restored.view().state.pending_uploads.is_empty());
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 0, 0)
    );
    shell.upload_fault = UploadFault::None;
    shell.run(
        &restored,
        Event::Refresh {
            permission: false,
            now: 40.0,
            time_zone: None,
        },
    )?;
    let state = shell.journal.as_ref().ok_or("no journal")?;
    assert_eq!(state.upload_intents.len(), 1);
    assert!(state.pending_uploads.is_empty());
    let restarted = restored_upload(&shell)?;
    // A new user command gets a fresh receipt ID; the previous failed Copying
    // receipt remains intact while its upload intent is reconciled read-only.
    let mut retry = retry_copy_event(&shell);
    if let Event::Copy { id, .. } = &mut retry {
        *id = "retry-after-reload".into();
    }
    shell.run(&restarted, retry)?;
    assert!(
        restarted.view().error.is_none(),
        "{:?}",
        restarted.view().error
    );
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 1, 0)
    );
    Ok(())
}

#[test]
fn schema2_upload_journals_resume_after_fresh_visible_scan_without_new_post() -> Result<(), String>
{
    for fault in [UploadFault::Read, UploadFault::PostLost] {
        let mut shell = Shell::new();
        shell.source.assets[0].captured_at = Some(20.0);
        shell.upload_fault = fault;
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Copy))?;
        let mut old = serde_json::to_value(shell.journal.as_ref().ok_or("no journal")?)
            .map_err(|e| e.to_string())?;
        old["schemaVersion"] = json!(2);
        for field in [
            "metadataOperations",
            "externalImports",
            "immichLiveOperations",
            "immichLiveUnstartedClosures",
        ] {
            old.as_object_mut().ok_or("object")?.remove(field);
        }
        for field in ["pendingUploads", "uploadIntents"] {
            for entry in old[field].as_array_mut().ok_or("journal array")? {
                entry["source"]
                    .as_object_mut()
                    .ok_or("source")?
                    .remove("appleVisibility");
            }
        }
        let migrated = suwop_core::app::CatalogFixture::try_from(old)?;
        for source in migrated
            .pending_uploads
            .iter()
            .map(|p| &p.source)
            .chain(migrated.upload_intents.iter().map(|i| &i.source))
        {
            assert_eq!(
                source.apple_visibility,
                suwop_core::domain::AppleVisibility::Unknown
            );
        }
        let restored = core_from_state(migrated);
        shell.upload_fault = UploadFault::None;
        shell.run(&restored, retry_copy_event(&shell))?;
        assert!(
            restored.view().error.is_none(),
            "{:?}",
            restored.view().error
        );
        assert_eq!(shell.writes, 1);
        assert_eq!(shell.metadata_writes, 1);
        assert!(restored.view().state.pending_uploads.is_empty());
        assert!(restored.view().state.upload_intents.is_empty());
    }
    Ok(())
}

#[test]
fn apple_change_after_upload_intent_persist_prevents_the_post() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.observe_write = Some(ObserveWrite::Post);
    let core = core();
    shell.run(&core, copy_event(&shell, TransferIntent::Copy))?;
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (0, 0, 0)
    );
    assert!(core.view().error.is_some());
    assert_eq!(
        shell
            .journal
            .as_ref()
            .ok_or("no durable pre-post intent")?
            .upload_intents
            .len(),
        1
    );
    Ok(())
}

/// Answer effects until native deletion is requested, then stop as a crash or
/// cancellation would: the deletion request is never answered.
fn run_until_trash(shell: &mut Shell, core: &TestCore, event: Event) -> Result<bool, String> {
    let mut effects = core.process_event(event);
    let mut n = 0;
    while !effects.is_empty() {
        n += 1;
        if n > 500 {
            return Err("effect loop did not terminate".into());
        }
        let Effect::Io(mut request) = effects.remove(0);
        if matches!(request.operation, ShellOperation::AppleTrash { .. }) {
            return Ok(true);
        }
        let response = match shell.handle(request.operation.clone()) {
            Ok(value) => ShellResponse {
                value: Some(value),
                error: None,
            },
            Err(e) => ShellResponse {
                value: None,
                error: Some(e),
            },
        };
        effects.extend(
            core.resolve(&mut request, response)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(false)
}

#[test]
fn a_deletion_stage_saved_before_a_crash_is_never_deleted_again_after_restart() -> Result<(), String>
{
    let mut shell = Shell::new();
    {
        let first = core();
        shell.run(&first, copy_event(&shell, TransferIntent::Move))?;
        assert!(run_until_trash(&mut shell, &first, move_event())?);
    }
    assert_eq!(shell.deleted, 0);
    assert_eq!(
        shell
            .catalog
            .as_ref()
            .ok_or("catalog")?
            .read(|tx| tx.receipt("receipt"))
            .map_err(|e| e.to_string())?
            .ok_or("receipt")?
            .value
            .phase,
        TransferPhase::DeletingSource
    );
    let restarted = restored_upload(&shell)?;
    // Without a live attempt the saved phase is only recovered to uncertainty.
    for _ in 0..2 {
        shell.run(&restarted, move_event())?;
        assert!(restarted.view().error.is_some());
        assert_eq!(shell.deleted, 0);
        assert!(!shell.order.contains(&"trash"));
        assert_eq!(
            restarted.receipt("receipt")?.phase,
            TransferPhase::DeletionUncertain
        );
    }
    assert_eq!(
        restarted.receipt("receipt")?.phase,
        TransferPhase::DeletionUncertain
    );
    Ok(())
}

/// An Immich original listed by a refresh and copied into Apple Photos with
/// an explicit Move.
fn immich_to_apple_copied(shell: &mut Shell) -> Result<TestCore, String> {
    shell.remote_listing = vec![shell.remote_asset()];
    let core = core();
    shell.run(
        &core,
        Event::Refresh {
            permission: false,
            now: 10.0,
            time_zone: None,
        },
    )?;
    let key = core
        .view()
        .state
        .snapshots
        .iter()
        .filter(|s| s.provider == Provider::Immich)
        .flat_map(|s| s.assets.iter())
        .map(|a| a.key.clone())
        .next()
        .ok_or("no Immich asset")?;
    shell.run(
        &core,
        Event::CopyTo {
            keys: vec![key],
            destination: Provider::Apple,
            intent: TransferIntent::Move,
            id: "receipt".into(),
            now: 10.0,
        },
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Copied);
    Ok(core)
}

#[test]
fn an_immich_to_apple_move_deletes_the_immich_source_after_its_saved_stage() -> Result<(), String> {
    let mut shell = Shell::new();
    let core = immich_to_apple_copied(&mut shell)?;
    shell.order.clear();
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_eq!(shell.deleted, 1);
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Moved);
    Ok(())
}

#[test]
fn an_apple_destination_change_revokes_an_immich_source_deletion() -> Result<(), String> {
    let mut shell = Shell::new();
    let core = immich_to_apple_copied(&mut shell)?;
    // Apple access changes after the destination was verified and the
    // deletion stage was saved, while the Immich re-reads are in flight.
    shell.observe_write = Some(ObserveWrite::Deletion);
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.deleted, 0);
    assert!(!shell.order.contains(&"trash"));
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Copied);
    Ok(())
}

#[test]
fn a_lost_immich_delete_response_is_never_retried_after_reload() -> Result<(), String> {
    let mut shell = Shell::new();
    let core = immich_to_apple_copied(&mut shell)?;
    shell.uncertain_delete = true;
    shell.run(&core, move_event())?;
    assert_eq!(shell.deleted, 1);
    assert_eq!(
        core.receipt("receipt")?.phase,
        TransferPhase::DeletionUncertain
    );
    shell.uncertain_delete = false;
    core.catalog.recover_open().map_err(|e| e.to_string())?;
    let restarted = TestCore::resume(
        TestApp,
        suwop_core::app::TestLibrary {
            state: suwop_core::app::CatalogFixture::default(),
            model: suwop_core::app::Model {
                ready: true,
                session: Some(test_session("immich")),
                ..suwop_core::app::Model::with_catalog(core.catalog.clone())
            },
        },
    );
    assert_eq!(
        restarted.receipt("receipt")?.phase,
        TransferPhase::DeletionUncertain
    );
    shell.run(&restarted, move_event())?;
    assert!(restarted.view().error.is_some());
    assert_eq!(shell.deleted, 1);
    Ok(())
}

#[test]
fn an_unsaved_deletion_stage_issues_no_delete_and_leaves_the_move_retryable() -> Result<(), String>
{
    let core = core();
    let mut shell = Shell::new();
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    core.catalog
        .fail_commit(1, suwop_repository::StoreError::Storage.into())
        .map_err(|e| e.to_string())?;
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.deleted, 0);
    // Memory matches the durable journal: the unsaved phase is not kept.
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Copied);

    shell.run(&core, move_event())?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_eq!(shell.deleted, 1);
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Moved);
    Ok(())
}

#[test]
fn an_access_change_after_the_deletion_stage_stops_before_native_deletion() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    shell.observe_write = Some(ObserveWrite::Deletion);
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.deleted, 0);
    assert!(!shell.order.contains(&"trash"));
    // Provably never submitted: the durable receipt returns to Copied rather
    // than becoming DeletionUncertain.
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Copied);
    Ok(())
}

#[test]
fn recovery_revokes_the_live_deletion_attempt() -> Result<(), String> {
    let mut shell = Shell::new();
    let core = core();
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    let catalog = core.catalog.clone();
    suwop_repository::fixture::on_receipt_commit(move |phase| {
        if phase == TransferPhase::DeletingSource as i64 {
            assert!(catalog.recover_open().is_ok());
        }
    });
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.deleted, 0);
    assert_eq!(
        core.receipt("receipt")?.phase,
        TransferPhase::DeletionUncertain
    );
    Ok(())
}

#[test]
fn failed_move_result_commit_never_reissues_deletion() -> Result<(), String> {
    let mut shell = Shell::new();
    let core = core();
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    core.catalog
        .fail_commit(2, suwop_repository::StoreError::Storage.into())
        .map_err(|e| e.to_string())?;
    shell.run(&core, move_event())?;
    assert_eq!(
        core.receipt("receipt")?.phase,
        TransferPhase::DeletingSource
    );
    assert_eq!(shell.deleted, 1);
    shell.run(&core, move_event())?;
    assert_eq!(
        core.receipt("receipt")?.phase,
        TransferPhase::DeletionUncertain
    );
    assert_eq!(shell.deleted, 1);
    Ok(())
}

#[test]
fn a_move_cannot_complete_against_another_immich_account() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
    let state = shell.journal.clone().ok_or("no journal")?;
    let other = TestCore::resume(
        TestApp,
        suwop_core::app::TestLibrary {
            state,
            model: suwop_core::app::Model {
                ready: true,
                session: Some(test_session("another-server#another-owner")),
                ..suwop_core::app::Model::with_catalog(shell.catalog.clone().ok_or("catalog")?)
            },
        },
    );
    let requests = shell.http_requests;
    shell.run(&other, move_event())?;
    assert!(other.view().error.is_some());
    assert_eq!(shell.deleted, 0);
    assert_eq!(shell.http_requests, requests);
    assert_eq!(other.receipt("receipt")?.phase, TransferPhase::Copied);
    Ok(())
}

#[test]
fn identical_independent_originals_copy_but_never_authorize_a_move() -> Result<(), String> {
    let mut shell = Shell::new();
    let mut twin = shell.source.assets[0].clone();
    twin.key.asset_id = "twin".into();
    twin.resources[0].id = "1".into();
    let mut file = shell.source.files[0].clone();
    file.resource = twin.resources[0].clone();
    shell.source.assets.push(twin);
    shell.source.files.push(file);
    let core = core_from_state(CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        snapshots: vec![LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: shell.source.assets.clone(),
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        }],
        ..CatalogFixture::default()
    });
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    let receipt = core.receipt("receipt")?.clone();
    assert_eq!(receipt.phase, TransferPhase::Copied);
    assert_ne!(receipt.move_blockers(), [] as [String; 0]);
    shell.run(&core, move_event())?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.deleted, 0);
    Ok(())
}

#[test]
fn migrated_legacy_receipts_never_authorize_deletion() -> Result<(), String> {
    for version in [1, 8] {
        let mut shell = Shell::new();
        shell.run(&core(), copy_event(&shell, TransferIntent::Move))?;
        let mut raw = serde_json::to_value(shell.journal.as_ref().ok_or("no journal")?)
            .map_err(|e| e.to_string())?;
        raw["receipts"] = json!(
            shell
                .catalog
                .as_ref()
                .ok_or("catalog")?
                .read(|tx| tx.recent_receipts(None, 1))
                .map_err(|e| e.to_string())?
        );
        raw["schemaVersion"] = json!(version);
        for field in [
            "metadataOperations",
            "externalImports",
            "immichLiveOperations",
            "immichLiveUnstartedClosures",
        ] {
            raw.as_object_mut().ok_or("library")?.remove(field);
        }
        for receipt in raw["receipts"].as_array_mut().ok_or("receipts")? {
            receipt.as_object_mut().ok_or("receipt")?.remove("intent");
        }
        let restored = core_from_state(suwop_core::app::CatalogFixture::try_from(raw)?);
        assert_eq!(restored.receipt("receipt")?.intent, TransferIntent::Copy);
        shell.run(&restored, move_event())?;
        assert!(restored.view().error.is_some());
        assert_eq!(shell.deleted, 0);
    }
    Ok(())
}

#[test]
fn apple_change_after_metadata_intent_persist_prevents_the_put() -> Result<(), String> {
    let mut shell = Shell::new();
    shell.source.assets[0].captured_at = Some(20.0);
    shell.observe_write = Some(ObserveWrite::Put);
    let core = core();
    shell.run(&core, copy_event(&shell, TransferIntent::Copy))?;
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 0, 0)
    );
    assert!(core.view().error.is_some());
    assert_eq!(
        shell
            .journal
            .as_ref()
            .ok_or("no durable pre-put intent")?
            .pending_uploads[0]
            .phase,
        suwop_core::immich::UploadPhase::MetadataStarted
    );
    Ok(())
}

#[cfg(feature = "test-support")]
mod catalog_refresh {
    use super::*;
    use crate::library::TestLibrary;
    use suwop_core::{domain::Presence, session::SessionSnapshot};
    type Test = Result<(), Box<dyn std::error::Error>>;

    fn refresh(library: &mut TestLibrary, shell: &mut Shell) -> Result<(), String> {
        library.refresh(|op| shell.handle(op).map_err(Into::into))
    }

    #[test]
    fn verified_apple_photo_remains_visible_during_immich_listing() -> Test {
        let mut library = TestLibrary::new()?;
        let mut shell = Shell::new();
        refresh(&mut library, &mut shell)?;
        let previous = library.gallery()?.tiles[0].preview.key.clone();
        library.model.session = Some(test_session("immich"));
        let mut observed = false;
        library.refresh_observed(|op, model| {
            if matches!(&op,ShellOperation::Http(req) if req.url.ends_with("/search/metadata")) {
                assert!(model.busy);
                let page = crate::queries::page(
                    &model.catalog,
                    &SessionSnapshot::from_model(model),
                    suwop_core::browser::BrowserOptions::default(),
                )
                .map_err(|e| e.to_string())?;
                assert_eq!(page.tiles[0].preview.key, previous);
                observed = true;
            }
            shell.handle(op).map_err(Into::into)
        })?;
        assert!(observed);
        Ok(())
    }

    #[test]
    fn workflow_crash_at_each_receipt_commit() -> Test {
        use TransferPhase::{Copied, Copying, DeletingSource, DeletionUncertain, Moved};
        const CHILD: &str = "SUWOP_WORKFLOW_CRASH";
        const ROOT: &str = "SUWOP_WORKFLOW_ROOT";
        for (intent, phases) in [
            (TransferIntent::Copy, &[Copying, Copied][..]),
            (
                TransferIntent::Move,
                &[Copying, Copied, DeletingSource, Moved][..],
            ),
        ] {
            for (i, &phase) in phases.iter().enumerate() {
                let point = format!("{intent:?}-{phase:?}");
                if let Ok(child) = std::env::var(CHILD) {
                    if child != point {
                        continue;
                    }
                    let root =
                        std::path::PathBuf::from(std::env::var_os(ROOT).ok_or("missing root")?);
                    let mut library = TestLibrary::open(&root)?;
                    let mut shell = Shell::new();
                    refresh(&mut library, &mut shell)?;
                    library.model.session = Some(test_session("immich"));
                    let core = TestCore::resume(TestApp, library.model.into());
                    suwop_repository::fixture::on_receipt_commit(move |p| {
                        if p == phase as i64 {
                            std::process::exit(86);
                        }
                    });
                    shell.run(&core, copy_event(&shell, intent))?;
                    if intent == TransferIntent::Move {
                        shell.run(&core, move_event())?;
                    }
                    return Err("receipt commit missing".into());
                }
                let root = std::env::temp_dir()
                    .join(format!("suwop-workflow-{}-{point}", std::process::id()));
                std::fs::create_dir(&root)?;
                let status = std::process::Command::new(std::env::current_exe()?)
                    .args([
                        "--exact",
                        "workflow::catalog_refresh::workflow_crash_at_each_receipt_commit",
                    ])
                    .env(CHILD, &point)
                    .env(ROOT, &root)
                    .status()?;
                assert_eq!(status.code(), Some(86), "{point}");
                {
                    let mut library = TestLibrary::open(&root)?;
                    library.catalog.recover_open()?;
                    let row = library
                        .catalog
                        .read(|tx| tx.receipt("receipt"))?
                        .ok_or("missing receipt")?;
                    assert_eq!(
                        row.rev,
                        i64::try_from(i + 1)? + i64::from(phase == DeletingSource)
                    );
                    let expected = if phase == DeletingSource {
                        DeletionUncertain
                    } else {
                        phase
                    };
                    assert_eq!(row.value.phase, expected);
                    let mut shell = Shell::new();
                    refresh(&mut library, &mut shell)?;
                    library.model.session = Some(test_session("immich"));
                    let core = TestCore::resume(TestApp, library.model.into());
                    if intent == TransferIntent::Copy || expected != Copied {
                        shell.run(&core, move_event())?;
                        assert!(core.view().error.is_some());
                    }
                    assert_eq!(shell.deleted, 0);
                    assert_eq!(core.receipt("receipt")?.phase, expected);
                }
                std::fs::remove_dir_all(root)?;
            }
        }
        Ok(())
    }

    #[test]
    fn apple_gallery_sweeps_unseen_photos_and_closes_on_change() -> Test {
        let mut library = TestLibrary::new()?;
        let mut shell = Shell::new();
        let mut second = shell.source.assets[0].clone();
        second.key.asset_id = "second".into();
        second.name = "another.jpg".into();
        second.resources[0].name.clone_from(&second.name);
        second.resources[0].sha1 = Some("2".repeat(40));
        second.captured_at = Some(1000.);
        shell.source.assets.push(second.clone());
        refresh(&mut library, &mut shell)?;
        assert_eq!(library.gallery()?.tiles.len(), 2);
        shell.source.assets.pop();
        refresh(&mut library, &mut shell)?;
        assert!(library.catalog.read(|tx| tx.asset(&second.key))?.is_none());
        let page = library.gallery()?;
        assert_eq!(page.tiles.len(), 1);
        assert_eq!(page.tiles[0].preview.key, shell.source.assets[0].key);
        assert!(
            suwop_core::app::Suwop
                .update(Event::AppleChanged, &mut library.model)
                .is_done()
        );
        assert!(library.gallery()?.tiles.is_empty());
        assert!(
            library
                .catalog
                .read(|tx| tx.asset(&shell.source.assets[0].key))?
                .is_some()
        );
        Ok(())
    }

    #[test]
    fn immich_presence_requires_full_apple_coverage() -> Test {
        let mut library = TestLibrary::new()?;
        library.model.session = Some(test_session("immich"));
        let mut shell = Shell::new();
        shell.source.assets.clear();
        shell.remote_listing = vec![shell.remote_asset()];
        refresh(&mut library, &mut shell)?;
        let page = library.gallery()?;
        assert_eq!(page.tiles.len(), 1);
        assert_eq!(page.tiles[0].preview.key.provider, Provider::Immich);
        assert_eq!(page.tiles[0].presence, Presence::ImmichOnly);
        shell.apple_scan = Some(Ok(json!(LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: vec![],
            access: ScanAccess::Limited,
            scanned_at: Some(11.),
        })));
        refresh(&mut library, &mut shell)?;
        assert!(SessionSnapshot::from_model(&library.model).apple_ok);
        assert_eq!(library.gallery()?.tiles[0].presence, Presence::Unverified);
        shell.apple_scan = Some(Ok(Value::Null));
        shell.remote_listing.clear();
        refresh(&mut library, &mut shell)?;
        assert!(!SessionSnapshot::from_model(&library.model).apple_ok);
        assert!(library.gallery()?.tiles.is_empty());
        Ok(())
    }

    #[test]
    fn refresh_groups_photos_by_the_days_of_the_device() -> Test {
        use suwop_core::query::{DateSections, Grouping};
        let mut library = TestLibrary::new()?;
        let mut shell = Shell::new();
        // 08:30 on 1 June in Tokyo.
        shell.source.assets[0].captured_at = Some(1_780_270_200.);
        for (zone, day) in [
            (None, 20_260_531),
            (Some("Asia/Tokyo"), 20_260_601),
            (Some("Unknown/Zone"), 20_260_601),
            (None, 20_260_601),
        ] {
            library.run(
                Event::Refresh {
                    permission: false,
                    now: 10.,
                    time_zone: zone.map(Into::into),
                },
                |op, _| shell.handle(op).map_err(Into::into),
            )?;
            assert_eq!(library.model.error, None);
            let session = SessionSnapshot::from_model(&library.model);
            let days = DateSections {
                spec: suwop_core::browser::BrowserOptions::default(),
                grouping: Grouping::Days,
                after: None,
                limit: 8,
            };
            let page = library
                .catalog
                .snapshot(|tx, seq| days.read(tx, &session, seq.0))?;
            assert_eq!(page.sections[0].key, Some(day), "{zone:?}");
        }
        Ok(())
    }

    #[test]
    fn interrupted_scan_does_not_leave_apple_previews_visible() -> Test {
        let mut library = TestLibrary::new()?;
        let mut shell = Shell::new();
        library.catalog.fail_commit(
            4,
            suwop_repository::CommitError::Rejected(suwop_repository::StoreError::Storage),
        )?;
        assert!(refresh(&mut library, &mut shell).is_err());
        assert!(library.gallery()?.tiles.is_empty());
        refresh(&mut library, &mut shell)?;
        assert_eq!(library.gallery()?.tiles.len(), 1);
        Ok(())
    }
}

#[test]
#[ignore = "scripts/perf/catalog_bench.py --refresh"]
fn refresh_probe() -> Result<(), Box<dyn std::error::Error>> {
    use suwop_core::app::{Model, Suwop};
    let root = std::env::var("SUWOP_REFRESH_ROOT")?;
    let port = std::env::var("SUWOP_REFRESH_PORT")?.parse::<u16>()?;
    let catalog = suwop_repository::Catalog::open(std::path::Path::new(&root))?;
    catalog.write(|tx| tx.scope(Provider::Apple, "apple"))?;
    let mut model = Model::with_catalog(catalog.clone());
    model.ready = true;
    let mut session = test_session("immich");
    session.endpoint = format!("http://127.0.0.1:{port}/api");
    model.session = Some(session);
    let core = crux_core::Core::new_with(Suwop, model);
    let client = ureq::Agent::new_with_defaults();
    catalog.flush_fixture()?;
    let barrier = |message: &str| -> std::io::Result<()> {
        use std::io::Write;
        writeln!(std::io::stdout(), "{message}")?;
        std::io::stdin().read_line(&mut String::new())?;
        Ok(())
    };
    barrier("READY")?;
    let mut pending = std::collections::VecDeque::from(core.process_event(Event::Refresh {
        permission: false,
        now: 1_800_000_000.0,
        time_zone: None,
    }));
    let mut files = 0;
    while let Some(Effect::Io(mut req)) = pending.pop_front() {
        let value = match &req.operation {
            ShellOperation::AppleScanOpen { scope, .. } => serde_json::to_value(LibrarySnapshot {
                provider: Provider::Apple,
                scope: scope.clone(),
                access: ScanAccess::Full,
                scanned_at: None,
                assets: vec![],
            })?,
            ShellOperation::Http(http) => {
                let body = if http.url.ends_with("/search/metadata") {
                    client
                        .post(&http.url)
                        .send_json(http.body.as_ref().ok_or("missing page")?)?
                        .body_mut()
                        .read_json::<Value>()?
                } else if http.url.contains("/asset-files?") {
                    files += 1;
                    json!([])
                } else {
                    return Err("unexpected HTTP effect".into());
                };
                serde_json::to_value(HttpResponse {
                    status: 200,
                    body,
                    path: None,
                })?
            }
            _ => return Err("unexpected effect".into()),
        };
        pending.extend(core.resolve(
            &mut req,
            ShellResponse {
                value: Some(value),
                error: None,
            },
        )?);
    }
    assert_eq!(core.view().error, None);
    assert_eq!(files, 100_000);
    barrier("DONE")?;
    assert!(
        catalog
            .read(|tx| tx.scope_rows(true))?
            .iter()
            .any(|s| s.provider == Provider::Immich && s.count == 100_000)
    );
    Ok(())
}

fn refresh_remote(shell: &mut Shell, core: &TestCore) -> Result<(), String> {
    shell.run(
        core,
        Event::Refresh {
            permission: false,
            now: 10.0,
            time_zone: None,
        },
    )
}

#[test]
fn interrupted_listing_keeps_committed_pages_unavailable_until_next_complete_scan()
-> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    shell.remote_listing = vec![shell.remote_asset()];
    refresh_remote(&mut shell, &core)?;
    let key = AssetKey {
        provider: Provider::Immich,
        scope: "immich".into(),
        asset_id: ID.into(),
    };
    let mut changed = shell.remote_asset();
    changed["isFavorite"] = json!(true);
    shell.pages = [
        json!({"assets":{"items":[changed],"nextCursor":"later"}}),
        json!({"assets":{"items":[]}}),
    ]
    .into();
    refresh_remote(&mut shell, &core)?;
    assert!(core.view().error.is_some());
    assert!(core.asset(&key)?.is_favorite);
    assert!(
        core.view()
            .state
            .snapshots
            .iter()
            .any(|s| s.provider == Provider::Immich && s.access == ScanAccess::Unavailable)
    );
    refresh_remote(&mut shell, &core)?;
    assert!(core.view().error.is_none());
    assert!(!core.asset(&key)?.is_favorite);
    assert!(
        core.view()
            .state
            .snapshots
            .iter()
            .any(|s| s.provider == Provider::Immich
                && s.access == ScanAccess::Full
                && s.assets.len() == 1)
    );
    Ok(())
}

fn photos_found(core: &TestCore, word: &str) -> Result<u32, Box<dyn std::error::Error>> {
    Ok(core
        .catalog
        .read(|tx| {
            suwop_core::query::GalleryLayout {
                spec: suwop_core::browser::BrowserOptions {
                    query: word.into(),
                    ..Default::default()
                },
                grouping: suwop_core::query::Grouping::All,
            }
            .read(tx, &super::queries::session(), 0)
        })?
        .total)
}

#[test]
fn a_refresh_makes_tags_searchable_without_another_request()
-> Result<(), Box<dyn std::error::Error>> {
    let core = core();
    let mut shell = Shell::new();
    let listed = shell.remote_asset();
    shell.remote_listing = vec![listed.clone()];
    refresh_remote(&mut shell, &core)?;
    let untagged = shell.http_requests;
    let family = json!({"id":"b","name":"家族","value":"家族"});
    for (tags, counts) in [
        (
            json!([{"id":"a","name":"海","value":"旅行/海"}, family]),
            (1, 1),
        ),
        (json!([family]), (0, 1)),
        (json!([]), (0, 0)),
    ] {
        let mut details = listed.clone();
        details["tags"] = tags;
        shell.remote_details = Some(details);
        shell.http_requests = 0;
        refresh_remote(&mut shell, &core)?;
        assert!(core.view().error.is_none());
        let found = (photos_found(&core, "旅行")?, photos_found(&core, "家族")?);
        assert_eq!(found, counts);
        assert_eq!(shell.http_requests, untagged);
    }
    Ok(())
}

/// Immich 2.7 lists stacks but no tags, and Suwop reads no details of a photo whose stack is known.
/// It also answers with no people at all, whoever is on the photo.
#[test]
fn tags_and_people_that_an_older_server_does_not_list_are_unread_rather_than_absent()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = test_session("immich");
    session.version = Version {
        major: 2,
        minor: 7,
        patch: 5,
    };
    let state = CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        ..CatalogFixture::default()
    };
    let core = core_with_session(state, session);
    let mut shell = Shell::new();
    let mut listed = shell.remote_asset();
    listed["createdAt"] = json!("1970-01-01T00:00:01Z");
    listed["visibility"] = json!("timeline");
    listed["stack"] = Value::Null;
    listed["people"] = json!([]);
    let mut details = listed.clone();
    details["tags"] = json!([{"id":"a","name":"海","value":"旅行/海"}]);
    shell.remote_details = Some(details);
    shell.pages = [json!([listed])].into();
    refresh_remote(&mut shell, &core)?;
    assert_eq!(core.view().error, None);
    assert_eq!(shell.http_requests, 2);
    let known = core.catalog.read(crate::fixtures::listed_facts)?;
    let facts = known.get(ID).ok_or("the photo is not listed")?;
    assert_eq!((&facts.keywords, &facts.people), (&None, &None));
    assert_eq!(facts.caption.as_deref(), Some(""));

    let learned = AssetMetadata {
        keywords: Some(vec!["家族".into()]),
        people: Some(vec![AssetPerson {
            id: "p".into(),
            name: "花子".into(),
        }]),
        caption: Some("以前の説明".into()),
        ..AssetMetadata::default()
    };
    core.catalog.write(|tx| {
        tx.put_metadata(&[AssetMetadataEntry {
            key: AssetKey {
                provider: Provider::Immich,
                scope: "immich".into(),
                asset_id: ID.into(),
            },
            metadata: learned.clone(),
        }])
    })?;
    shell.pages = [json!([listed])].into();
    refresh_remote(&mut shell, &core)?;
    let known = core.catalog.read(crate::fixtures::listed_facts)?;
    let facts = known.get(ID).ok_or("the photo is not listed")?;
    assert_eq!(facts.keywords, learned.keywords);
    assert_eq!(facts.people, learned.people);
    assert_eq!(facts.caption.as_deref(), Some(""));
    Ok(())
}

#[test]
fn details_that_cannot_be_used_leave_the_known_tags_alone() -> Result<(), Box<dyn std::error::Error>>
{
    for (field, value, found) in [
        ("isFavorite", json!(false), (0, 1)),
        ("updatedAt", json!("1970-01-01T00:00:11Z"), (1, 0)),
        ("visibility", json!("locked"), (1, 0)),
        ("isTrashed", json!(true), (1, 0)),
        (
            "ownerId",
            json!("33333333-3333-4333-8333-333333333333"),
            (1, 0),
        ),
        ("id", Value::Null, (1, 0)),
        ("tags", Value::Null, (1, 0)),
    ] {
        let core = core();
        let mut shell = Shell::new();
        let mut details = shell.remote_asset();
        let mut listed = details.clone();
        listed["people"] = json!([{"id":"p","name":"花子","isHidden":false}]);
        shell.remote_listing = vec![listed];
        details["tags"] = json!([{"id":"a","name":"以前","value":"以前"}]);
        shell.remote_details = Some(details.clone());
        refresh_remote(&mut shell, &core)?;
        details["tags"] = json!([{"id":"b","name":"以後","value":"以後"}]);
        details[field] = value;
        shell.remote_details = Some(details);
        refresh_remote(&mut shell, &core)?;
        let tags = (photos_found(&core, "以前")?, photos_found(&core, "以後")?);
        assert_eq!(tags, found, "{field}");
        assert_eq!(photos_found(&core, "花子")?, 1, "{field}");
    }
    Ok(())
}

#[test]
fn a_listing_makes_captions_and_shown_people_searchable() -> Result<(), Box<dyn std::error::Error>>
{
    let core = core();
    let mut shell = Shell::new();
    let mut described = shell.remote_asset();
    described["exifInfo"]["description"] = json!("夏祭り");
    described["exifInfo"]["iso"] = json!("unreadable");
    described["people"] = json!([
        {"id":"p","name":"花子","isHidden":false},
        {"id":"h","name":"太郎","isHidden":true}
    ]);
    shell.remote_listing = vec![described.clone()];
    refresh_remote(&mut shell, &core)?;
    assert!(core.view().error.is_none());
    let found = |word: &str| photos_found(&core, word);
    assert_eq!((found("夏祭り")?, found("花子")?), (1, 1));
    assert_eq!(found("太郎")?, 0);
    described["exifInfo"]["description"] = json!("冬");
    shell.remote_listing = vec![described];
    refresh_remote(&mut shell, &core)?;
    assert_eq!((found("夏祭り")?, found("冬")?), (0, 1));
    Ok(())
}

#[test]
fn live_parent_and_video_match_across_pages_in_either_order_but_never_across_scans()
-> Result<(), String> {
    for reverse in [false, true] {
        let core = core();
        let mut shell = Shell::new();
        let mut parent = shell.remote_asset();
        let mut video = shell.remote_asset();
        let id = "33333333-3333-4333-8333-333333333333";
        shell.sidecar = true;
        parent["livePhotoVideoId"] = json!(id);
        parent["stack"] = json!({"id":OWNER,"primaryAssetId":ID,"assetCount":2});
        video["id"] = json!(id);
        video["type"] = json!("VIDEO");
        video["originalFileName"] = json!("live.mov");
        let (first, last) = if reverse {
            (&video, &parent)
        } else {
            (&parent, &video)
        };
        shell.pages = [
            json!({"assets":{"items":[first],"nextCursor":"more"}}),
            json!({"assets":{"items":[last],"nextCursor":null}}),
        ]
        .into();
        refresh_remote(&mut shell, &core)?;
        let key = AssetKey {
            provider: Provider::Immich,
            scope: "immich".into(),
            asset_id: ID.into(),
        };
        let record = core.asset(&key)?;
        assert!(record.inventory_complete);
        assert_eq!(record.resources[1].name, "live.mov");
        assert_eq!(record.resources[2].role, ResourceRole::Auxiliary);
        assert_eq!(
            record
                .immich_stack_membership
                .ok_or("missing stack")?
                .primary_asset_id,
            ID
        );
        shell.remote_listing = vec![parent];
        refresh_remote(&mut shell, &core)?;
        assert!(!core.asset(&key)?.inventory_complete);
    }
    Ok(())
}
#[test]
fn ordinary_image_and_its_former_video_are_no_longer_a_live_pair() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    let mut parent = shell.remote_asset();
    let mut video = shell.remote_asset();
    video["id"] = json!("33333333-3333-4333-8333-333333333333");
    video["type"] = json!("VIDEO");
    video["originalFileName"] = json!("live.mov");
    parent["livePhotoVideoId"] = video["id"].clone();
    shell.remote_listing = vec![parent, video.clone()];
    let key = AssetKey {
        provider: Provider::Immich,
        scope: "immich".into(),
        asset_id: ID.into(),
    };
    refresh_remote(&mut shell, &core)?;
    let live = core.asset(&key)?;
    assert!(live.inventory_complete);
    assert_eq!(live.resources[1].role, ResourceRole::LiveVideo);

    shell.remote_listing = vec![shell.remote_asset(), video];
    refresh_remote(&mut shell, &core)?;
    assert!(core.view().error.is_none());
    let image = core.asset(&key)?;
    assert!(image.inventory_complete);
    assert!(
        image
            .resources
            .iter()
            .all(|r| r.role != ResourceRole::LiveVideo)
    );
    core.catalog
        .write(|tx| {
            let scope = tx.scope(Provider::Immich, "immich")?;
            let scan = tx.begin_scan(scope)?;
            assert_eq!(tx.live_pairs::<Value>(scan, "")?, []);
            tx.cancel_scan(scan)
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[test]
fn repeated_immich_page_does_not_rewrite_photos() -> Result<(), String> {
    let core = core();
    let mut shell = Shell::new();
    let asset = shell.remote_asset();
    shell.pages = [
        json!({"assets":{"items":[asset],"nextCursor":"more"}}),
        json!({"assets":{"items":[asset],"nextCursor":null}}),
    ]
    .into();
    let before = core.catalog.seq();
    refresh_remote(&mut shell, &core)?;
    assert!(core.view().error.is_none());
    let suwop_repository::Changes::Since(_, changes) = core.catalog.changes_since(before) else {
        return Err("missing changes".into());
    };
    assert_eq!(changes.iter().filter(|c| !c.photos.is_empty()).count(), 1);
    Ok(())
}
