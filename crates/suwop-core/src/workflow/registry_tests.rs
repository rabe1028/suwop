//! The common copy/Move orchestration driven through injected fakes that
//! implement only some abilities, as a new service would.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use serde_json::json;

use super::Runtime;
use crate::{
    app::{CatalogFixture, Context, Effect, Event, ShellFailure, ShellOperation, ShellResponse},
    domain::{
        AppleVisibility, AssetKey, FileSignature, ImmichStackState, LibrarySnapshot, PhotoResource,
        Provider, ResourceRole, ScanAccess, StoredAsset, TransferBundle, TransferFile,
        TransferIntent, TransferPhase,
    },
    immich::{Session, Version},
    provider::{
        Abilities, CreatedCopies, ExportRequest, ImportRequest, ImportWindow, Io, OriginalExport,
        OriginalImport, ReadIo, Registry, authorize_import,
    },
};

const SHA1: &str = "1111111111111111111111111111111111111111";

fn asset(provider: Provider, scope: &str, id: &str) -> StoredAsset {
    StoredAsset {
        immich_parent_revision: None,
        immich_visibility: None,
        immich_stack: ImmichStackState::Unknown,
        immich_stack_membership: None,
        apple_visibility: AppleVisibility::Visible,
        key: AssetKey {
            provider,
            scope: scope.into(),
            asset_id: id.into(),
        },
        name: "photo.jpg".into(),
        captured_at: Some(10.0),
        modified_at: None,
        revision: "revision".into(),
        resources: vec![PhotoResource {
            id: id.into(),
            name: "photo.jpg".into(),
            role: ResourceRole::Image,
            sha1: Some(SHA1.into()),
            bytes: Some(3),
        }],
        is_favorite: false,
        latitude: None,
        longitude: None,
        inventory_complete: true,
        is_offline: false,
        deletion_blockers: vec![],
    }
}

fn bundle(asset: StoredAsset) -> TransferBundle {
    TransferBundle {
        files: vec![TransferFile {
            resource: asset.resources[0].clone(),
            path: "/fake/original".into(),
            signature: FileSignature {
                sha256: "a".repeat(64),
                bytes: 3,
            },
        }],
        assets: vec![asset],
    }
}

/// Export only: a read-only source.
struct FakeSource {
    exports: AtomicUsize,
}

impl OriginalExport for FakeSource {
    fn export<'a>(
        &'a self,
        _io: ReadIo<'a>,
        _request: ExportRequest<'a>,
    ) -> Io<'a, TransferBundle, ShellFailure> {
        self.exports.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(bundle(asset(Provider::Apple, "apple", "source"))) })
    }
}

/// Copy destination without deletion, metadata or albums.
struct FakeDestination {
    imports: AtomicUsize,
    readbacks: AtomicUsize,
}

impl OriginalExport for FakeDestination {
    fn export<'a>(
        &'a self,
        _io: ReadIo<'a>,
        request: ExportRequest<'a>,
    ) -> Io<'a, TransferBundle, ShellFailure> {
        self.readbacks.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(originals(request.keys)) })
    }
}

impl OriginalImport for FakeDestination {
    fn scope(&self) -> &'static str {
        "remote"
    }

    fn supports_move(&self) -> bool {
        true
    }

    fn admit(&self, _window: &dyn ImportWindow, _keys: &[AssetKey]) -> Result<(), String> {
        Ok(())
    }

    fn import<'a>(
        &'a self,
        _io: ReadIo<'a>,
        _window: &'a mut dyn ImportWindow,
        request: ImportRequest<'a>,
    ) -> Io<'a, CreatedCopies> {
        Box::pin(async move {
            authorize_import(request.stage, request.receipt, request.bundle)?;
            self.imports.fetch_add(1, Ordering::SeqCst);
            Ok(CreatedCopies(
                request
                    .bundle
                    .assets
                    .iter()
                    .map(|a| asset(Provider::Immich, "remote", &a.key.asset_id).key)
                    .collect(),
            ))
        })
    }
}

fn runtime(ctx: &Context, registry: Registry) -> Runtime<'_> {
    let mut state = CatalogFixture {
        schema_version: crate::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        ..CatalogFixture::default()
    };
    state.snapshots.push(LibrarySnapshot {
        provider: Provider::Apple,
        scope: "apple".into(),
        assets: vec![asset(Provider::Apple, "apple", "source")],
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
    });
    let catalog = crate::session::temporary_catalog();
    let access = crate::session::SessionAccess::default();
    crate::session::seed(&catalog, &access, &state);
    Runtime {
        roster: crate::workflow::roster::Roster::fixture(),
        revisions: crate::journal_store::Revisions::default(),
        catalog,
        access,
        refresh: crate::workflow::RefreshStatus::Pending,
        records: Box::default(),
        owned_metadata: None,
        ordinary_selected: std::sync::Arc::default(),
        denied_content: std::collections::BTreeSet::new(),
        ordinary_generation: Arc::default(),
        started_ordinary_generation: 0,
        ordinary_revision: "fixture".into(),
        session_published: true,
        apple_generation: Arc::default(),
        started_generation: 0,
        reversion_started: false,
        preferred_preview: None,
        ctx,
        ready: true,
        session: Some(Session {
            ordinary_content_guard: None,
            ordinary_content_context: None,
            endpoint: "https://fixture.example/api".into(),
            key: "key".into(),
            user_id: "owner".into(),
            scope: "remote".into(),
            version: Version {
                major: 3,
                minor: 2,
                patch: 4,
            },
        }),
        workspace: None,
        editing_token: None,
        copy_plan: None,
        scoped_import: None,
        injected_registry: Some(registry),
    }
}

type Observed = Arc<Mutex<Option<(Result<(), String>, Vec<TransferPhase>)>>>;

/// Run one copy through the workflow and answer its native effects.
fn copy(registry: Registry, intent: TransferIntent) -> Result<(Observed, usize), String> {
    let observed: Observed = Arc::default();
    let sink = observed.clone();
    let mut command = crux_core::Command::<Effect, Event>::new(move |ctx| async move {
        let mut runtime = runtime(&ctx, registry);
        let source = asset(Provider::Apple, "apple", "source").key;
        let result = runtime
            .copy_to(&[source], Provider::Immich, intent, "receipt", 1.0)
            .await;
        let phases = runtime
            .catalog
            .read(|tx| tx.receipt("receipt"))
            .ok()
            .flatten()
            .into_iter()
            .map(|r| r.value.phase)
            .collect();
        if let Ok(mut slot) = sink.lock() {
            *slot = Some((result, phases));
        }
    });
    let mut effects_seen = 0;
    for _ in 0..50 {
        let effects: Vec<_> = command.effects().collect();
        if effects.is_empty() {
            return Ok((observed, effects_seen));
        }
        for Effect::Io(mut effect) in effects {
            effects_seen += 1;
            let value = match &effect.operation {
                ShellOperation::Workspace { .. } => json!("/fake"),
                _ => return Err("only journal and workspace effects are expected".into()),
            };
            effect
                .resolve(ShellResponse {
                    value: Some(value),
                    error: None,
                })
                .map_err(|_| "resolve")?;
        }
    }
    Err("effect loop did not terminate".into())
}

#[test]
fn a_copy_only_fake_service_runs_the_common_copy_and_cannot_be_moved() -> Result<(), String> {
    let source = Arc::new(FakeSource {
        exports: AtomicUsize::new(0),
    });
    let destination = Arc::new(FakeDestination {
        imports: AtomicUsize::new(0),
        readbacks: AtomicUsize::new(0),
    });
    let registry = Registry::new(
        Abilities {
            export: Some(source.clone() as Arc<dyn OriginalExport>),
            ..Abilities::default()
        },
        Some(Abilities {
            export: Some(destination.clone() as Arc<dyn OriginalExport>),
            import: Some(destination.clone() as Arc<dyn OriginalImport>),
            ..Abilities::default()
        }),
        None,
    );

    let (observed, effects) = copy(registry.clone(), TransferIntent::Copy)?;
    let (result, phases) = observed
        .lock()
        .map_err(|_| "lock")?
        .take()
        .ok_or("copy did not finish")?;
    assert_eq!(result, Ok(()));
    assert_eq!(phases, [TransferPhase::Copied]);
    assert_eq!(effects, 1);
    assert_eq!(source.exports.load(Ordering::SeqCst), 1);
    assert_eq!(destination.imports.load(Ordering::SeqCst), 1);
    assert_eq!(destination.readbacks.load(Ordering::SeqCst), 1);

    // The fake source has no deletion ability: a Move stops before any effect.
    let (observed, effects) = copy(registry, TransferIntent::Move)?;
    let (result, phases) = observed
        .lock()
        .map_err(|_| "lock")?
        .take()
        .ok_or("move did not finish")?;
    assert!(result.is_err());
    assert_eq!(phases, [] as [crate::domain::TransferPhase; 0]);
    assert_eq!(effects, 0);
    assert_eq!(destination.imports.load(Ordering::SeqCst), 1);
    Ok(())
}

fn original(key: &AssetKey) -> StoredAsset {
    let mut a = asset(key.provider, &key.scope, &key.asset_id);
    if let Ok(n) = key.asset_id.parse::<usize>() {
        a.resources[0].sha1 = Some(format!("{n:040x}"));
        a.name = format!("{n}.jpg");
        a.resources[0].name.clone_from(&a.name);
    }
    a
}
fn originals(keys: &[AssetKey]) -> TransferBundle {
    let assets: Vec<_> = keys.iter().map(original).collect();
    let files = assets
        .iter()
        .map(|a| {
            let mut f = bundle(a.clone()).files.remove(0);
            if let Ok(n) = a.key.asset_id.parse::<usize>() {
                f.signature.sha256 = format!("{n:064x}");
            }
            f
        })
        .collect();
    TransferBundle { assets, files }
}

use crate::gallery_selection::SelectionCommand;
const ID: &str = "33333333-3333-4333-8333-333333333333";

fn deletable_photo(key: &AssetKey) -> crate::domain::AppleFacts {
    crate::domain::AppleFacts {
        asset: original(key),
        full_access: true,
        can_delete: true,
        burst: false,
        shared: false,
        live: false,
        metadata: None,
    }
}

fn run_selection(action: SelectionCommand) -> Result<(), Box<dyn std::error::Error>> {
    let (model, keys) = selected_library()?;
    let trash = matches!(action, SelectionCommand::TrashApple { .. });
    let transfer = matches!(action, SelectionCommand::Copy { .. });
    let event = action.resolve(&model)?;
    let catalog = model.catalog.clone();
    let registry = selection_registry();
    let mut command = crux_core::Command::<Effect, Event>::new(move |ctx| async move {
        let mut r = runtime(&ctx, registry);
        r.catalog = model.catalog;
        r.access = model.access;
        let result = r.execute_loaded(event).await;
        assert!(result.is_ok(), "{result:?}");
    });
    let mut seen = std::collections::BTreeSet::new();
    let mut confirmations = 0;
    let mut count = 0;
    let mut id = String::new();
    loop {
        let effects: Vec<_> = command.effects().collect();
        if effects.is_empty() {
            break;
        }
        for Effect::Io(mut effect) in effects {
            let mut record = |request: Vec<AssetKey>| {
                count += 1;
                for key in request {
                    assert!(seen.insert(key));
                }
            };
            let value = match &effect.operation {
                ShellOperation::Workspace { id: workspace } => {
                    id.clone_from(workspace);
                    json!("/fake")
                }
                ShellOperation::Cleanup { .. } => json!(null),
                ShellOperation::AppleFavorite { expected, value } => {
                    assert!(*value);
                    record(expected.iter().map(|w| w.key.clone()).collect());
                    json!(
                        expected
                            .iter()
                            .map(|w| StoredAsset {
                                is_favorite: *value,
                                ..original(&w.key)
                            })
                            .collect::<Vec<_>>()
                    )
                }
                ShellOperation::AppleTrashInspect { scope, keys } => {
                    json!(crate::trash::AppleTrashInspection {
                        scope: scope.clone(),
                        full_access: true,
                        assets: keys.iter().map(deletable_photo).collect()
                    })
                }
                ShellOperation::ConfirmAppleTrash { .. } => {
                    confirmations += 1;
                    json!(true)
                }
                ShellOperation::AppleExport { keys, .. } => {
                    if transfer {
                        record(keys.clone());
                    }
                    json!(originals(keys))
                }
                ShellOperation::AppleTrashApply { assets } => {
                    let row = catalog
                        .read(|tx| tx.journal::<crate::trash::AppleTrashOperation>(&id))?
                        .ok_or("missing journal")?
                        .value;
                    assert_eq!(row.outcome, crate::trash::AppleTrashOutcome::Unknown);
                    assert_eq!(&row.assets, assets);
                    record(assets.iter().map(|a| a.key.clone()).collect());
                    json!({"applied":true})
                }
                other => return Err(format!("unexpected {other:?}").into()),
            };
            effect
                .resolve(ShellResponse {
                    value: Some(value),
                    error: None,
                })
                .map_err(|_| "resolve")?;
        }
    }
    if transfer {
        assert_move_receipt(&catalog, &keys)?;
    }
    assert_eq!(confirmations, usize::from(trash));
    assert_eq!(count, 1);
    assert_eq!(seen, keys.into_iter().collect());
    Ok(())
}

fn assert_move_receipt(
    catalog: &suwop_repository::Catalog,
    keys: &[AssetKey],
) -> Result<(), Box<dyn std::error::Error>> {
    let receipts = catalog.read(|tx| tx.recent_receipts(None, 2))?;
    assert_eq!(receipts.len(), 1);
    let receipt = &receipts[0];
    assert_eq!(receipt.id, ID);
    assert_eq!(receipt.intent, TransferIntent::Move);
    assert_eq!(receipt.phase, TransferPhase::Copied);
    assert_eq!(
        receipt
            .source
            .iter()
            .map(|a| a.key.clone())
            .collect::<std::collections::BTreeSet<_>>(),
        keys.iter().cloned().collect()
    );
    assert_eq!(receipt.destination.len(), keys.len());
    assert_eq!(catalog.read(|tx| tx.receipts_touching(keys))?, receipts);
    Ok(())
}

#[test]
fn two_thousand_apple_favorites_use_one_request() -> Result<(), Box<dyn std::error::Error>> {
    run_selection(SelectionCommand::Favorite { value: true })
}
#[test]
fn two_thousand_apple_deletions_use_one_staged_request() -> Result<(), Box<dyn std::error::Error>> {
    run_selection(SelectionCommand::TrashApple { id: ID.into() })
}
#[test]
fn two_thousand_photos_move_on_one_receipt() -> Result<(), Box<dyn std::error::Error>> {
    run_selection(SelectionCommand::Copy {
        id: ID.into(),
        destination: crate::browser::GalleryDestinationKey {
            provider: Provider::Immich,
            scope: "remote".into(),
        },
        intent: TransferIntent::Move,
        now: 1.,
    })
}

fn selection_registry() -> Registry {
    let destination = Arc::new(FakeDestination {
        imports: AtomicUsize::new(0),
        readbacks: AtomicUsize::new(0),
    });
    let apple = Arc::new(super::AppleBackend::new("apple".into()));
    Registry::new(
        Abilities {
            export: Some(apple.clone()),
            deletion: Some(apple.clone()),
            favorite: Some(apple),
            ..Default::default()
        },
        Some(Abilities {
            export: Some(destination.clone()),
            import: Some(destination),
            ..Default::default()
        }),
        None,
    )
}

fn selected_library() -> Result<(crate::app::Model, Vec<AssetKey>), Box<dyn std::error::Error>> {
    let keys: Vec<_> = (1..=2000)
        .map(|n| asset(Provider::Apple, "apple", &n.to_string()).key)
        .collect();
    let model = crate::app::Model {
        ready: true,
        ..Default::default()
    };
    let snapshot = LibrarySnapshot {
        provider: Provider::Apple,
        scope: "apple".into(),
        assets: keys.iter().map(original).collect(),
        access: ScanAccess::Full,
        scanned_at: Some(1.),
    };
    model.access.grant(&snapshot);
    model.catalog.write(|tx| {
        tx.fixture_snapshot(&snapshot)?;
        tx.set_apple_gate(true)?;
        Ok(())
    })?;
    model.catalog.write(|tx| {
        for key in &keys {
            tx.select(tx.read().asset_pk(key)?)?;
        }
        Ok(())
    })?;
    Ok((model, keys))
}
