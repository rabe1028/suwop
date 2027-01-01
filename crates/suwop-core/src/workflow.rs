use crate::session::STORAGE_ERROR;
use crate::{
    app::{Context, Event, ShellFailure, ShellOperation, WorkflowKind, io},
    domain::{
        AssetKey, LibrarySnapshot, Provider, ScanAccess, StoredAsset, TransferBundle,
        TransferIntent, TransferPhase, TransferReceipt,
    },
    immich::{Asset, Session},
    metadata::AssetMetadataEntry,
    provider::{
        Ability, AmazonBackend, AppleBackend, CatalogListing, CreatedCopies, DeletionOutcome,
        ExportRequest, ImmichBackend, ImportRequest, ListRequest, ListResult, OriginalImport,
        ReadIo, Registry,
    },
    transfer_lifecycle::{DeletionAuthority, LifecycleEffect, LifecycleEvent},
    transport::OrdinarySessionGuard,
};
use futures::StreamExt;
use journal::JournalChange;
use serde_json::Value;
use std::collections::BTreeSet;
mod albums;
mod amazon;
mod apple_scan;
/// Swift must retire presentations synchronously if this build cannot
/// identify the assets touched by a continuous full-access notification.
pub const APPLE_HISTORY_ENABLED: bool = cfg!(feature = "apple-history");
mod apple_trash;
mod apple_visibility;
mod auto_copy;
mod both_trash;
mod collections;
mod current_media;
mod current_rendering;
mod current_sharing;
mod edit_paste;
mod editing;
mod external_import;
mod favorites;
mod immich_connections;
pub(crate) mod journal;
mod media;
mod metadata_admission;
mod metadata_extended;
mod original_audit;
mod raw_savings;
mod raw_stack;
#[cfg(test)]
mod registry_tests;
mod reversion;
pub(crate) mod roster;
mod scans;
mod sharing;
mod status;
pub(crate) use status::initial_status;
pub(crate) fn metadata_event_blocked(event: &Event, catalog: &suwop_repository::Catalog) -> bool {
    metadata_admission::blocked(event, catalog)
}
mod trash;
mod trash_fence;
mod upload_intents;
mod uploads;

#[derive(Clone, Copy)]
enum VerifiedWrite {
    Properties,
    AppleEdit,
    AppleReversion,
}

enum CatalogAccess {
    Full,
    Readable,
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub(crate) refresh_committed: bool,
    pub(crate) ordinary_selected: std::sync::Arc<suwop_repository::session::Rows>,
    pub preview_to_select: Option<AssetKey>,
    pub ready: bool,
    pub session: Option<Session>,
    pub status: String,
    pub error: Option<String>,
}
enum RefreshStatus {
    Pending,
    Committed,
}
struct Runtime<'a> {
    roster: roster::Roster,
    revisions: crate::journal_store::Revisions,
    catalog: std::sync::Arc<suwop_repository::Catalog>,
    access: crate::session::SessionAccess,
    refresh: RefreshStatus,
    records: Box<crate::journal_store::OperationRows>,
    owned_metadata: Option<String>,
    ordinary_selected: std::sync::Arc<suwop_repository::session::Rows>,
    denied_content: BTreeSet<AssetKey>,
    ordinary_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    started_ordinary_generation: u64,
    ordinary_revision: String,
    // Only a session the model already holds may be published before Finished.
    session_published: bool,
    // A generation comparison is a cancellation fence, not cross-thread data synchronization.
    // Capture once at workflow start; refresh must never renew an already granted read.
    apple_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    started_generation: u64,
    reversion_started: bool,
    preferred_preview: Option<AssetKey>,
    ctx: &'a Context,
    ready: bool,
    session: Option<Session>,
    workspace: Option<String>,
    editing_token: Option<String>,
    copy_plan: Option<auto_copy::Plan>,
    scoped_import: Option<crate::browser::GalleryDestinationKey>,
    /// Abilities installed in place of the real services (test seam).
    injected_registry: Option<Registry>,
}

pub async fn run(ctx: &Context, event: Event, model: &crate::app::Model) -> Outcome {
    run_in_library(
        ctx,
        event,
        Library {
            catalog: model.catalog.clone(),
            access: model.access.clone(),
            ready: model.ready,
            session: model.session.clone(),
        },
        model.apple_generation.clone(),
        BTreeSet::new(),
        model.ordinary_generation.clone(),
    )
    .await
}

pub(crate) struct Library {
    pub catalog: std::sync::Arc<suwop_repository::Catalog>,
    pub access: crate::session::SessionAccess,
    pub ready: bool,
    pub session: Option<Session>,
}

pub(crate) async fn run_in_library(
    ctx: &Context,
    event: Event,
    Library {
        catalog,
        access,
        ready,
        mut session,
    }: Library,
    apple_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    denied_content: BTreeSet<AssetKey>,
    ordinary_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Outcome {
    let started_generation = apple_generation.load(std::sync::atomic::Ordering::Relaxed);
    let started_ordinary_generation = ordinary_generation.load(std::sync::atomic::Ordering::SeqCst);
    let revision = crate::app::ordinary_revision(
        session.as_ref().map(|s| s.scope.as_str()),
        started_ordinary_generation,
    );
    if let Some(session) = &mut session {
        bind_ordinary_context(
            session,
            &ordinary_generation,
            started_ordinary_generation,
            &revision,
        );
    }
    let mut runtime = Runtime {
        roster: roster::Roster::default(),
        revisions: crate::journal_store::Revisions::default(),
        catalog,
        access,
        refresh: RefreshStatus::Pending,
        records: Box::default(),
        owned_metadata: None,
        ordinary_selected: std::sync::Arc::default(),
        ordinary_generation,
        started_ordinary_generation,
        ordinary_revision: revision.clone(),
        session_published: session.is_some(),
        denied_content,
        apple_generation,
        started_generation,
        reversion_started: false,
        preferred_preview: None,
        ctx,
        ready,
        session,
        workspace: None,
        editing_token: None,
        copy_plan: None,
        scoped_import: None,
        injected_registry: None,
    };
    let kind = event.policy().workflow;
    let mut result = if ready || matches!(event, Event::Initialize { .. }) {
        runtime.execute_loaded(event).await
    } else {
        Err("ローカル記録が利用できません。転送は無効です。".into())
    };
    if let Some(token) = runtime.editing_token.take() {
        let close: Result<Value, _> = io(ctx, ShellOperation::AppleEditClose { token }).await;
        if let Err(error) = close {
            // A native lease may still be using these files. Retain the private
            // workspace instead of deleting underneath the native session.
            runtime.workspace = None;
            result = Err(format!("編集用データを閉じられませんでした: {error}"));
        }
    }
    if let Some(path) = runtime.workspace.take() {
        let cleanup: Result<Value, _> = io(ctx, ShellOperation::Cleanup { path }).await;
        if kind.reports_workspace_cleanup()
            && let Err(error) = cleanup
        {
            result = Err(format!("作業ファイルを片付けられませんでした: {error}"));
        }
    }
    if let Some(session) = &mut runtime.session {
        session.ordinary_content_context = None;
        session.ordinary_content_guard = None;
    }
    workflow_outcome(runtime, kind, result)
}

fn workflow_outcome(
    runtime: Runtime<'_>,
    kind: WorkflowKind,
    result: Result<String, String>,
) -> Outcome {
    match result {
        Ok(status) => Outcome {
            refresh_committed: matches!(runtime.refresh, RefreshStatus::Committed),
            ordinary_selected: runtime.ordinary_selected,
            preview_to_select: runtime.preferred_preview,
            ready: runtime.ready,
            session: runtime.session,
            status,
            error: None,
        },
        Err(error) => Outcome {
            refresh_committed: matches!(runtime.refresh, RefreshStatus::Committed),
            ordinary_selected: std::sync::Arc::default(),
            preview_to_select: runtime.preferred_preview,
            ready: runtime.ready,
            session: runtime.session,
            status: match kind {
                WorkflowKind::Share => {
                    "共有処理で問題が発生しました。写真と転送履歴は変更していません。"
                }
                WorkflowKind::Playback => {
                    "再生処理で問題が発生しました。写真と転送履歴は変更していません。"
                }
                WorkflowKind::Revert if !runtime.reversion_started => {
                    "原本への復元を開始できませんでした。写真は変更していません。"
                }
                WorkflowKind::Revert | WorkflowKind::Edit | WorkflowKind::Metadata => {
                    "変更が保存済みの場合があります。一覧を更新して確認してください。"
                }
                WorkflowKind::CopyEdits | WorkflowKind::Other => {
                    "処理を完了できませんでした。元データと転送履歴を確認してください。"
                }
            }
            .into(),
            error: Some(error),
        },
    }
}
impl<'a> Runtime<'a> {
    /// Read authority bound to the access generations captured at start.
    fn read_io(&self) -> ReadIo<'a> {
        ReadIo::new(
            self.ctx,
            self.catalog.clone(),
            (
                self.ordinary_generation.clone(),
                self.started_ordinary_generation,
            ),
            (self.apple_generation.clone(), self.started_generation),
        )
    }

    /// Backends for the current immutable connection settings.
    fn registry(&self) -> Registry {
        if let Some(registry) = &self.injected_registry {
            return registry.clone();
        }
        Registry::services(
            AppleBackend::new(self.roster.apple_scope.clone()),
            self.session.clone().map(ImmichBackend::new),
            self.amazon_backend().ok(),
        )
    }

    fn amazon_backend(&self) -> Result<AmazonBackend, String> {
        let connection = self
            .roster
            .amazon_connection
            .clone()
            .ok_or("Amazon Photosに接続してください。")?;
        Ok(AmazonBackend::new(
            connection,
            self.ordinary_revision.clone(),
            OrdinarySessionGuard {
                generation: self.ordinary_generation.clone(),
                expected: self.started_ordinary_generation,
            },
        ))
    }
}

impl Runtime<'_> {
    async fn execute_loaded(&mut self, event: Event) -> Result<String, String> {
        if !matches!(event, Event::Initialize { .. }) {
            self.load_roster()?;
        }
        if matches!(event, Event::AppleAlbumsChanged) {
            self.reload_albums(Provider::Apple).await?;
            return Ok(String::new());
        }
        if let Event::AppleHistoryChanged { now } = event {
            let mut result = self.stream_apple(false, now, true).await;
            // Retry only a completed observer read, never its enclosing workflow.
            if matches!(result, Err(apple_scan::ScanError::Failed(_)))
                && !self.access.uncertain()
                && self.read_io().check_apple().is_ok()
            {
                self.invalidate(Provider::Apple);
                if !self.access.uncertain() {
                    result = self.stream_apple(false, now, true).await;
                }
            }
            return match result {
                Ok(()) | Err(apple_scan::ScanError::Superseded) => Ok(String::new()),
                Err(apple_scan::ScanError::Failed(message)) => {
                    self.invalidate(Provider::Apple);
                    Err(message)
                }
            };
        }
        if let Event::Refresh { time_zone, .. } = &event {
            self.date_photos(time_zone.as_deref())?;
        }
        self.revisions
            .load_event(&self.catalog, &mut self.records, &event)
            .map_err(|_| crate::journal_store::ERROR)?;
        self.execute(event).await
    }

    async fn initialize(&mut self, scope: String) -> Result<String, String> {
        self.access.revoke(&self.catalog, None)?;
        self.ready = false;
        self.catalog
            .write(|tx| {
                if tx.read().kv::<String>("apple.scope")?.is_none() {
                    tx.put_kv("apple.scope", &scope, None)?;
                }
                Ok(())
            })
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        self.load_roster()?;
        self.invalidate_amazon();
        self.recover_imports().await?;
        self.records.external_imports.clear();
        self.ready = true;
        Ok("写真ライブラリを接続してください。".into())
    }

    /// Select one directly awaited operation future, rather than one generator containing
    /// every operation's inline state. No task/executor or effect is started at dispatch.
    fn execute(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        if metadata_event_blocked(&event, &self.catalog) {
            return Box::pin(async {
                Err("この写真には結果不明の情報変更があります。変更履歴で保存先の状態を確認してください。自動再送は行いません。".into())
            });
        }
        match event {
            Event::Initialize { scope } => Box::pin(async move { self.initialize(scope).await }),
            event => self.execute_ready(event),
        }
    }

    fn execute_import_share(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        match event {
            Event::InspectImport { id } => Box::pin(async move {
                self.inspect_import(&id).await?;
                Ok("取り込み先の確認を完了しました。".into())
            }),
            Event::ImportStaged {
                id,
                destination,
                items,
                now,
            } => Box::pin(async move {
                self.import_staged(&id, destination, items, now).await?;
                Ok("取り込み結果を記録しました。".into())
            }),
            Event::Duplicate {
                keys,
                destination,
                current,
                id,
                now,
            } => Box::pin(async move {
                self.duplicate(&keys, destination, current, &id, now)
                    .await?;
                Ok("複製結果を記録しました。".into())
            }),
            Event::ShareCurrentImages {
                keys,
                id,
                remove_location,
            } => Box::pin(
                async move { self.share_current_images(&keys, &id, remove_location).await },
            ),
            Event::ShareCurrentImage { key, id } => {
                Box::pin(async move { self.share_current_image(&key, &id).await })
            }
            _ => Box::pin(async { Err("不正な操作です。".into()) }),
        }
    }

    fn execute_metadata_event(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        match event {
            Event::EditMetadata { keys, edit, id } => {
                Box::pin(async move { self.edit_metadata(&keys, &edit, &id, None).await })
            }
            Event::ReadMetadata { keys } => {
                Box::pin(async move { self.read_metadata(&keys).await })
            }
            Event::InspectMetadata { operation_id } => {
                Box::pin(async move { self.inspect_metadata(&operation_id).await })
            }
            Event::RestoreMetadata {
                id,
                operation_id,
                original,
            } => Box::pin(async move { self.restore_metadata(&id, &operation_id, original).await }),
            _ => Box::pin(async { Err("不正な操作です。".into()) }),
        }
    }

    fn execute_transfer_event(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        match event {
            Event::Copy {
                keys,
                intent,
                id,
                now,
            } => Box::pin(async move {
                self.copy(&keys, intent, &id, now).await?;
                Ok("コピーを検証しました。元データは残っています。".into())
            }),
            Event::CompleteMove { id, workspace } => Box::pin(async move {
                self.complete_move(&id, &workspace).await?;
                Ok("移動が完了しました。転送元のゴミ箱を確認してください。".into())
            }),
            _ => Box::pin(async { Err("不正な操作です。".into()) }),
        }
    }

    fn execute_scoped_connection_event(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        match event {
            Event::Configure {
                address,
                key,
                allow_http,
                id,
                now,
            } => {
                Box::pin(async move { self.configure(&address, &key.0, allow_http, id, now).await })
            }
            Event::Disconnect => Box::pin(async move { self.disconnect().await }),
            Event::AddImmichConnection { settings, key, now } => {
                Box::pin(async move { self.add_immich_credential(settings, key.0, now).await })
            }
            Event::ActivateImmichConnection { scope } => {
                Box::pin(async move { self.activate_immich_connection(&scope).await })
            }
            Event::DisconnectImmichConnection { scope } => {
                Box::pin(async move { self.disconnect_immich_connection(&scope).await })
            }
            Event::ForgetUploadRecord { key } => {
                Box::pin(async move { self.forget_upload_record(&key).await })
            }
            Event::ForgetUploadIntent { scope, token } => {
                Box::pin(async move { self.forget_upload_intent(&scope, &token).await })
            }
            Event::SetAutoCopy { destination, mode } => {
                Box::pin(async move { self.set_copy(&destination, mode) })
            }
            Event::InspectOriginals {
                keys,
                destination,
                id,
                revision,
            } => Box::pin(async move {
                self.inspect_originals(&keys, &destination, &id, &revision)
                    .await
            }),
            Event::RepairRawStack {
                keys,
                destination,
                id,
                revision,
                jpeg,
                raw,
            } => Box::pin(async move {
                self.repair_raw_stack(&keys, &destination, &id, &revision, &[jpeg, raw])
                    .await
            }),
            Event::DiagnoseAppleRaw {
                keys,
                destination,
                id,
            } => Box::pin(async move { self.diagnose_apple_raw(&keys, &destination, &id).await }),
            Event::VerifyOriginals {
                keys,
                id,
                workspace,
            } => Box::pin(async move { self.verify_originals(&keys, &id, &workspace).await }),
            Event::CopyOriginals {
                keys,
                destination,
                revision,
                originals,
                id,
                now,
            } => Box::pin(async move {
                self.copy_originals(&keys, &destination, &revision, &originals, &id, now)
                    .await
            }),
            Event::CopyNext {
                keys,
                destination,
                repair,
                id,
                now,
            } => Box::pin(async move {
                self.copy_next(&keys, &destination, repair.as_ref(), &id, now)
                    .await
            }),
            Event::SetConnectionName { destination, name } => {
                Box::pin(async move { self.set_connection_name(destination, &name) })
            }
            Event::CopyToConnection {
                keys,
                destination,
                intent,
                id,
                now,
            } => Box::pin(async move {
                self.copy_to_scoped(&keys, &destination, intent, &id, now)
                    .await?;
                Ok("選択した保存先へのコピーを検証しました。".into())
            }),
            _ => Box::pin(async { Err("不正な操作です。".into()) }),
        }
    }

    fn execute_visibility_event(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        match event {
            Event::HideApple { keys, id } => {
                Box::pin(async move { self.hide_apple(&keys, &id).await })
            }
            Event::UnhideApple { record_id, id } => {
                Box::pin(async move { self.unhide_apple(&record_id, &id).await })
            }
            Event::InspectAppleVisibility { record_id } => {
                Box::pin(async move { self.inspect_visibility_record(&record_id).await })
            }
            _ => Box::pin(async move { Err("不正な操作です。".into()) }),
        }
    }

    fn execute_ready(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        match event {
            event @ (Event::ConfigureAmazon { .. }
            | Event::DisconnectAmazon
            | Event::AddAmazonConnection { .. }
            | Event::ActivateAmazonConnection { .. }
            | Event::ReconnectAmazonConnection { .. }
            | Event::DisconnectAmazonConnection { .. }
            | Event::ResolveAmazonUploads { .. }
            | Event::CopyTo { .. }) => self.execute_provider_event(event),
            event @ (Event::HideApple { .. }
            | Event::UnhideApple { .. }
            | Event::InspectAppleVisibility { .. }) => self.execute_visibility_event(event),
            Event::Refresh {
                permission, now, ..
            } => Box::pin(async move {
                self.refresh(permission, now).await?;
                Ok("一覧を更新しました。".into())
            }),
            event @ (Event::ForgetUploadRecord { .. }
            | Event::ForgetUploadIntent { .. }
            | Event::Configure { .. }
            | Event::Disconnect
            | Event::AddImmichConnection { .. }
            | Event::ActivateImmichConnection { .. }
            | Event::DisconnectImmichConnection { .. }
            | Event::SetAutoCopy { .. }
            | Event::InspectOriginals { .. }
            | Event::RepairRawStack { .. }
            | Event::DiagnoseAppleRaw { .. }
            | Event::VerifyOriginals { .. }
            | Event::CopyOriginals { .. }
            | Event::CopyNext { .. }
            | Event::SetConnectionName { .. }
            | Event::CopyToConnection { .. }) => self.execute_scoped_connection_event(event),
            Event::Index { id } => Box::pin(async move { self.index(&id).await }),
            Event::SetFavorite {
                keys,
                value,
                expected_apple,
            } => Box::pin(async move { self.favorite(&keys, value, &expected_apple).await }),
            event @ (Event::EditMetadata { .. }
            | Event::InspectMetadata { .. }
            | Event::ReadMetadata { .. }
            | Event::RestoreMetadata { .. }) => self.execute_metadata_event(event),
            Event::EditCollection { provider, edit } => {
                Box::pin(async move { self.edit_collection(provider, &edit).await })
            }
            Event::EditImage { key, id } => {
                Box::pin(async move { self.edit_image(&key, &id).await })
            }
            Event::CopyPhotoEdits { key, options, id } => {
                Box::pin(async move { self.copy_photo_edits(&key, options, &id).await })
            }
            Event::PastePhotoEdits { keys, id } => {
                Box::pin(async move { self.paste_photo_edits(&keys, &id).await })
            }
            Event::PasteSelectedPhotoEdits { anchors, id } => Box::pin(async move {
                let keys = self.selected_paste_keys(&anchors)?;
                self.paste_photo_edits(&keys, &id).await
            }),
            Event::ResolveEditPaste { key, id } => {
                Box::pin(async move { self.resolve_edit_paste(&key, &id).await })
            }
            Event::RevertImage { key, id } => {
                Box::pin(async move { self.revert_image(&key, &id).await })
            }
            Event::Share { keys, id } => Box::pin(async move { self.share(&keys, &id).await }),
            event @ (Event::InspectImport { .. }
            | Event::ImportStaged { .. }
            | Event::Duplicate { .. }
            | Event::ShareCurrentImages { .. }
            | Event::ShareCurrentImage { .. }) => self.execute_import_share(event),
            Event::Play { keys, id } => Box::pin(async move { self.play(&keys, &id).await }),
            Event::RefreshAlbums => Box::pin(async move { self.refresh_albums().await }),
            Event::RefreshTrash { now } => Box::pin(async move { self.refresh_trash(now).await }),
            Event::TrashBoth { keys, id } => {
                Box::pin(async move { self.trash_both(&keys, &id).await })
            }
            Event::TrashApple { keys, id } => {
                Box::pin(async move { self.trash_apple(&keys, &id, None).await })
            }
            Event::ResolveAppleTrash { id } => {
                Box::pin(async move { self.resolve_apple_trash(&id).await })
            }
            Event::ChangeTrash { keys, action, id } => {
                Box::pin(async move { self.change_trash(&keys, action, &id).await })
            }
            Event::ResolveTrash { id } => Box::pin(async move { self.resolve_trash(&id).await }),
            Event::CreateAlbum { provider, title } => {
                Box::pin(async move { self.create_album(provider, &title).await })
            }
            Event::EditAlbum { key, edit } => {
                Box::pin(async move { self.edit_album(&key, &edit).await })
            }
            event @ (Event::Copy { .. } | Event::CompleteMove { .. }) => {
                self.execute_transfer_event(event)
            }
            _ => Box::pin(async move { Err("不正な操作です。".into()) }),
        }
    }
    fn preserve_original_fingerprints(&self, fresh: &mut [StoredAsset]) {
        for record in fresh {
            let cached = self.catalog.read(|tx| tx.asset(&record.key)).ok().flatten();
            if let Some(old) = cached.iter().find(|old| {
                old.key == record.key
                    && (record.key.provider != Provider::Amazon || old.revision == record.revision)
            }) {
                if record.key.provider == Provider::Amazon {
                    crate::amazon::preserve_fingerprints(old, record);
                } else {
                    crate::metadata::preserve_original_fingerprints(old, record);
                }
            }
        }
    }
    fn store_records(&self, fresh: &[StoredAsset]) -> Result<(), String> {
        self.catalog
            .store_verified(fresh)
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        Ok(())
    }
    fn invalidate_key_accounts(&mut self, keys: &[AssetKey]) {
        for k in keys {
            self.access.invalidate_scope(k.provider, &k.scope);
        }
    }
    fn finish_verified_write(
        &mut self,
        keys: &[AssetKey],
        result: Result<Vec<StoredAsset>, String>,
        write: VerifiedWrite,
    ) -> Result<(), String> {
        let invalidate = |runtime: &mut Self| match write {
            VerifiedWrite::Properties => runtime.invalidate_key_accounts(keys),
            VerifiedWrite::AppleEdit | VerifiedWrite::AppleReversion => {
                runtime.invalidate(Provider::Apple);
            }
        };
        match result {
            Ok(mut fresh) => {
                if matches!(write, VerifiedWrite::Properties) {
                    self.preserve_original_fingerprints(&mut fresh);
                }
                if let Err(error) = self.store_records(&fresh) {
                    invalidate(self);
                    return Err(error);
                }
                if matches!(write, VerifiedWrite::AppleReversion)
                    && self.read_io().check_apple().is_err()
                {
                    invalidate(self);
                }
                Ok(())
            }
            Err(error) => {
                // A lost response may follow a committed write, so do not retry.
                invalidate(self);
                Err(error)
            }
        }
    }
    async fn index_original(
        &self,
        key: &AssetKey,
        n: usize,
    ) -> Result<Vec<StoredAsset>, ShellFailure> {
        if key.provider != Provider::Apple {
            return Ok(self
                .export(std::slice::from_ref(key), &format!("index-{n}"))
                .await?
                .assets);
        }
        let keys = std::slice::from_ref(key);
        self.check_content_keys(keys)?;
        self.check_key_fences(keys)?;
        let reply: crate::app::auto_index::Fingerprints = crate::app::io_with_failure(
            self.ctx,
            ShellOperation::AppleFingerprint {
                keys: vec![key.clone()],
                network: true,
                expected: None,
            },
        )
        .await?;
        self.check_content_generation(keys)?;
        if !matches!(reply.assets.as_slice(), [record] if record.key == *key && record.content_visible() && record.fingerprints_complete())
        {
            return Err(ShellFailure::Failed("原本を照合できません。".into()));
        }
        Ok(reply.assets)
    }
    async fn index(&mut self, id: &str) -> Result<String, String> {
        self.workspace(id).await?;
        let mut total = 0;
        let mut cursor = 0;
        loop {
            let page = self
                .catalog
                .read(|tx| tx.index_page(cursor))
                .map_err(|_| crate::session::STORAGE_ERROR)?;
            if page.is_empty() {
                break;
            }
            for (pk, key) in page {
                cursor = pk;
                if self.access.access(key.provider, &key.scope) != ScanAccess::Unavailable
                    && !self.denied(&key)
                {
                    total += 1;
                }
            }
        }
        let mut failures = 0;
        let mut after = 0;
        let mut n = 0;
        loop {
            let page = self
                .catalog
                .read(|tx| tx.index_page(after))
                .map_err(|_| crate::session::STORAGE_ERROR)?;
            if page.is_empty() {
                break;
            }
            for (pk, key) in &page {
                after = *pk;
                if self.access.access(key.provider, &key.scope) == ScanAccess::Unavailable
                    || self.denied(key)
                {
                    continue;
                }
                self.ctx.send_event(Event::FetchProgress {
                    status: format!("原本を照合中 {} / {total}", n + 1),
                });
                match self.index_original(key, n).await {
                    Ok(assets) => {
                        self.store_records(&assets)?;
                    }
                    Err(error @ ShellFailure::Cancelled) => {
                        self.publish_progress("記録を保存しました。", true);
                        return Err(error.into());
                    }
                    Err(_) => failures += 1,
                }
                if n % 20 == 0 {
                    self.publish_progress("記録を保存しました。", true);
                }
                n += 1;
            }
        }
        self.publish_progress("記録を保存しました。", true);
        Ok(format!("原本の照合が完了しました（失敗 {failures} 件）。"))
    }
    fn save_row<R: suwop_repository::journal::JournalRecord>(
        &mut self,
        r: &R,
        native: bool,
        assets: &[StoredAsset],
    ) -> Result<(), String> {
        self.revisions
            .save(&self.catalog, r, native, assets)
            .map_err(|e| crate::journal_store::failure(&self.access, e))
    }
    fn progress(&self, status: &str) {
        self.publish_progress(status, false);
    }
    fn publish_progress(&self, status: &str, clear_count_progress: bool) {
        self.ctx.send_event(Event::Progress {
            session: None,
            status: status.into(),
            clear_count_progress,
        });
    }
    async fn workspace(&mut self, id: &str) -> Result<(), String> {
        self.workspace = Some(io(self.ctx, ShellOperation::Workspace { id: id.into() }).await?);
        Ok(())
    }
    fn directory(&self, name: &str) -> Result<String, String> {
        Ok(format!(
            "{}/{name}",
            self.workspace.as_deref().ok_or("作業領域がありません。")?
        ))
    }
    fn date_photos(&self, zone: Option<&str>) -> Result<(), String> {
        let Some(zone) = zone else {
            return Ok(());
        };
        self.catalog
            .set_timeline_zone(zone)
            .map_err(|e| crate::journal_store::failure(&self.access, e))
    }

    async fn refresh(&mut self, permission: bool, now: f64) -> Result<(), String> {
        self.check_content_generation(&[])?;
        self.begin_refresh()?;
        let mut errors = Vec::new();
        // An observer may already have refreshed Apple during connection IO.
        // An older connection must neither open a stale scan nor retire its grant.
        if self.read_io().check_apple().is_ok() && self.access.start_apple_check(Some(now)) {
            self.ctx.send_event(Event::FetchProgress {
                status: "Apple Photos の一覧を確認中…".into(),
            });
            if let Err(apple_scan::ScanError::Failed(message)) =
                self.stream_apple(permission, now, false).await
            {
                self.invalidate(Provider::Apple);
                errors.push(message);
            }
            self.ctx
                .send_event(Event::AppleCheckCompleted { error: None });
        }
        if self.roster.connection.is_some()
            || self.session.is_some()
            || self.roster.amazon_connection.is_some()
        {
            self.ctx.send_event(Event::FetchProgress {
                status: "接続先の一覧を確認中…".into(),
            });
        }
        let mut failed_scope = None;
        if let Err(e) = self.ensure_session().await {
            self.session = None;
            if let Ok(Some(scope)) = self.active_immich_scope() {
                self.invalidate_immich_scope(&scope);
                failed_scope = Some(scope);
            }
            errors.push(e);
        }
        self.refresh_immich(now, failed_scope.as_deref(), &mut errors)
            .await?;
        match self.refresh_amazon(now).await {
            Ok(None) => {}
            // A Limited partial catalog at the page cap is kept, not invalidated.
            Ok(Some(warning)) => errors.push(warning),
            Err(error) => return Err(error),
        }
        self.check_content_generation(&[])?;
        self.ctx.send_event(Event::FetchProgress {
            status: "取得したカタログを保存中…".into(),
        });
        self.refresh = RefreshStatus::Committed;
        self.check_content_generation(&[])?;
        self.progress("記録を保存しました。");
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }
    async fn refresh_immich(
        &mut self,
        now: f64,
        skip: Option<&str>,
        errors: &mut Vec<String>,
    ) -> Result<(), String> {
        let mut scopes: BTreeSet<String> = self
            .roster
            .immich_connections
            .iter()
            .map(|c| c.scope.clone())
            .collect();
        if let Some(session) = &self.session {
            scopes.insert(session.scope.clone());
        }
        let scopes: Vec<String> = scopes.into_iter().collect();
        for (index, scope) in scopes.iter().enumerate() {
            if skip == Some(scope.as_str()) {
                continue;
            }
            let session = match self.immich_session_for_scope(scope).await {
                Ok(session) => session,
                Err(error) => {
                    self.invalidate_immich_scope(scope);
                    errors.push(error);
                    continue;
                }
            };
            if let Some(connection) = self
                .roster
                .immich_connections
                .iter_mut()
                .find(|c| c.scope == *scope)
                && connection.version != session.version
            {
                connection.version.clone_from(&session.version);
                self.save_roster()?;
            }
            if let Err(error) = self.refresh_immich_scope(&session, now, errors).await {
                for unfinished in &scopes[index..] {
                    self.invalidate_immich_scope(unfinished);
                }
                return Err(error);
            }
        }
        Ok(())
    }

    async fn refresh_immich_scope(
        &mut self,
        session: &Session,
        now: f64,
        errors: &mut Vec<String>,
    ) -> Result<(), String> {
        let backend = ImmichBackend::new(session.clone());
        let ListResult::Immich(mut pages) = backend
            .list(
                self.read_io(),
                ListRequest {
                    permission: false,
                    now,
                },
            )
            .await?
        else {
            return Err(STORAGE_ERROR.into());
        };
        let scan = self.begin_remote(Provider::Immich, &session.scope)?;
        let mut completed = 0;
        let result = async {
            let mut live = false;
            loop {
                let page = match session.listing_page(self.ctx, &mut pages).await {
                    Ok(Some(page)) => page,
                    Ok(None) => break,
                    Err(error) => {
                        errors.push(error);
                        return Ok(false);
                    }
                };
                self.check_content_generation(&[])?;
                live |= self.stage_live_page(scan, &page)?;
                let facts = pages.take_facts();
                self.hydrate_immich(session, now, &page, facts, scan, &mut completed)
                    .await?;
            }
            if live {
                self.complete_live_pairs(session, scan)?;
            }
            self.finish_remote(
                scan,
                Provider::Immich,
                &session.scope,
                ScanAccess::Full,
                now,
            )?;
            Ok(true)
        }
        .await;
        if !matches!(result, Ok(true)) {
            self.invalidate_immich_scope(&session.scope);
            self.catalog
                .write(|tx| tx.cancel_scan(scan))
                .map_err(|_| STORAGE_ERROR)?;
        }
        result.map(|_| ())
    }

    fn stage_live_page(
        &self,
        scan: suwop_repository::ScanId,
        page: &[Asset],
    ) -> Result<bool, String> {
        let mut related = page
            .iter()
            .filter(|a| a.live_photo_video_id.is_some() || a.media_type == "VIDEO")
            .peekable();
        if related.peek().is_some() {
            self.catalog
                .write(|tx| {
                    tx.stage_live(
                        scan,
                        related.map(|a| (a.id.as_str(), a.live_photo_video_id.as_deref(), a)),
                    )
                })
                .map_err(|_| STORAGE_ERROR)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn complete_live_pairs(
        &self,
        session: &Session,
        scan: suwop_repository::ScanId,
    ) -> Result<(), String> {
        let mut after = String::new();
        loop {
            self.check_content_generation(&[])?;
            let more = self
                .catalog
                .write(|tx| {
                    let pairs = tx.live_pairs::<Asset>(scan, &after)?;
                    if pairs.is_empty() {
                        return Ok(false);
                    }
                    let mut records = Vec::new();
                    for (parent, video) in pairs {
                        after.clone_from(&parent.id);
                        let key = AssetKey {
                            provider: Provider::Immich,
                            scope: session.scope.clone(),
                            asset_id: parent.id.clone(),
                        };
                        let Some(mut stored) = tx.read().asset(&key)? else {
                            continue;
                        };
                        if stored.inventory_complete
                            || !tx.scan_seen(scan, &parent.id)?
                            || !tx.scan_seen(scan, &video.id)?
                        {
                            continue;
                        }
                        if !parent.complete_live(&mut stored, &video) {
                            continue;
                        }
                        records.push(stored);
                    }

                    tx.scan_batch(scan, &records, &[])?;
                    Ok(true)
                })
                .map_err(|_| STORAGE_ERROR)?
                .value;
            if !more {
                return Ok(());
            }
        }
    }

    async fn hydrate_immich(
        &self,
        session: &Session,
        now: f64,
        assets: &[Asset],
        mut facts: crate::immich::facts::ListedFacts,
        scan: suwop_repository::ScanId,
        count: &mut usize,
    ) -> Result<(), String> {
        let mut records = Vec::new();
        let mut described = Vec::new();
        let mut completed = *count;
        let proofs = self.ordinary_selected.clone();

        {
            let pending: Vec<_> = assets
                .iter()
                .map(|asset| self.refresh_immich_record(session, asset))
                .collect();
            let mut hydration = futures::stream::iter(pending).buffer_unordered(32);
            while let Some(result) = hydration.next().await {
                self.check_content_generation(&[])?;
                let record = result?;
                completed += 1;
                if let Some((record, proof, keywords)) = record {
                    if proof.is_none()
                        && let Some(mut metadata) = facts.remove(&record.key.asset_id)
                    {
                        if metadata.keywords.is_none() {
                            metadata.keywords = keywords;
                        }
                        described.push(AssetMetadataEntry {
                            key: record.key.clone(),
                            metadata,
                        });
                    }
                    records.push(record);
                    if let Some(proof) = proof {
                        proofs
                            .put(&proof.proof_id, &proof)
                            .map_err(|_| crate::journal_store::ERROR)?;
                    }
                }
                if completed == 32 || completed == *count + assets.len() {
                    self.check_content_generation(&[])?;
                    self.catalog
                        .write(|tx| {
                            tx.scan_batch(scan, &records, &[])?;
                            tx.keep_known_words(&mut described)?;
                            tx.put_metadata(&described)
                        })
                        .map_err(|_| STORAGE_ERROR)?;
                    records.clear();
                    described.clear();
                    self.access.grant(&LibrarySnapshot {
                        provider: Provider::Immich,
                        scope: session.scope.clone(),
                        assets: Vec::new(),
                        access: ScanAccess::Limited,
                        scanned_at: Some(now),
                    });
                    self.ctx.send_event(Event::Progress {
                        // A session this workflow established changes the
                        // ordinary revision that its in-flight reads carry.
                        session: (self.session_published
                            && self
                                .session
                                .as_ref()
                                .is_some_and(|active| active.scope == session.scope))
                        .then(|| session.clone()),
                        status: "写真の詳細を取得しています。".into(),
                        clear_count_progress: false,
                    });
                }
                if completed.is_multiple_of(32) || completed == *count + assets.len() {
                    self.ctx.send_event(Event::FetchProgress {
                        status: format!("Immich の詳細を取得中: {completed} 件"),
                    });
                }
            }
        }
        *count = completed;
        Ok(())
    }
    async fn refresh_immich_record(
        &self,
        session: &Session,
        asset: &Asset,
    ) -> Result<
        Option<(
            StoredAsset,
            Option<crate::ordinary_selected::VerifiedPresentation>,
            Option<Vec<String>>,
        )>,
        String,
    > {
        let key = AssetKey {
            provider: Provider::Immich,
            scope: session.scope.clone(),
            asset_id: asset.id.clone(),
        };
        let visibility = self.visibility(&key)?;
        if visibility
            .iter()
            .any(|o| o.key == key && o.selected_observation.is_some())
        {
            return Ok(self
                .selected_candidate(session, &key)
                .await
                .map(|proof| (proof.asset.clone(), Some(proof), None)));
        }
        let tracked = visibility
            .iter()
            .filter(|o| o.key == key && o.observation.is_some())
            .collect::<Vec<_>>();
        if !tracked.is_empty() {
            let raw = self.visibility_reconciliation(session, &key).await;
            let verified = raw.ok().and_then(|v| {
                crate::immich_visibility::reconciliation_facts(
                    &v,
                    &session.scope,
                    &session.user_id,
                    &tracked,
                )
                .ok()
            });
            if !verified.is_some_and(|f| {
                f.key == key
                    && f.visibility != crate::immich_visibility::ImmichVisibility::Locked
                    && tracked.iter().all(|o| {
                        o.witness_digest == f.witness
                            && matches!(
                                o.observation,
                                Some(
                                    crate::immich_visibility::ImmichVisibility::Timeline
                                        | crate::immich_visibility::ImmichVisibility::Archive
                                )
                            )
                    })
            }) {
                return Ok(None);
            }
        }
        let (record, keywords) =
            crate::provider::hydrate_immich(session, &self.read_io(), asset).await?;
        Ok(Some((record, None, keywords)))
    }
    fn visibility(
        &self,
        key: &AssetKey,
    ) -> Result<Vec<crate::immich_visibility::ImmichVisibilityOperation>, String> {
        self.catalog
            .read(|tx| {
                crate::journal_store::Revisions::default().select(
                    tx,
                    |o: &crate::immich_visibility::ImmichVisibilityOperation| o.key == *key,
                )
            })
            .map_err(|_| crate::journal_store::ERROR.into())
    }
    async fn selected_candidate(
        &self,
        session: &Session,
        key: &AssetKey,
    ) -> Option<crate::ordinary_selected::VerifiedPresentation> {
        if self.denied(key)
            || self
                .catalog
                .read(|tx| {
                    Ok(tx.fences(std::slice::from_ref(key))?.iter().any(|(_, k)| {
                        matches!(
                            k,
                            suwop_repository::fences::FenceKind::AppProtected
                                | suwop_repository::fences::FenceKind::LiveHeld
                        )
                    }))
                })
                .unwrap_or(true)
        {
            return None;
        }
        let raw = self.selected_reconciliation(session, key).await.ok()?;
        let proof = crate::ordinary_selected::VerifiedPresentation::from_fresh(
            &raw,
            &self.catalog,
            session,
            self.started_ordinary_generation,
        )
        .ok()?;
        (proof.asset.key == *key).then_some(proof)
    }
    async fn selected_reconciliation(
        &self,
        session: &Session,
        key: &AssetKey,
    ) -> Result<Value, String> {
        self.check_content_generation(std::slice::from_ref(key))?;
        crate::immich::valid_id(&key.asset_id)?;
        if key.provider != Provider::Immich
            || key.scope != session.scope
            || !self
                .visibility(key)?
                .iter()
                .any(|o| o.key == *key && o.selected_observation.is_some())
        {
            return Err("確認記録がありません。".into());
        }
        let mut request = session.request(&format!("assets/{}", key.asset_id), "GET", None);
        request.ordinary_content_authorization =
            Some(crate::immich::OrdinaryContentAuthorization {
                source_keys: vec![key.clone()],
                expected_revision: self.ordinary_revision.clone(),
                purpose: crate::immich::OrdinaryContentPurpose::SelectedPresentationMetadata,
            });
        let response: crate::immich::HttpResponse =
            io(self.ctx, ShellOperation::Http(request)).await?;
        self.check_content_generation(std::slice::from_ref(key))?;
        crate::immich::check_status(response.status)?;
        Ok(response.body)
    }
    async fn visibility_reconciliation(
        &self,
        session: &Session,
        key: &AssetKey,
    ) -> Result<Value, String> {
        self.check_content_generation(std::slice::from_ref(key))?;
        crate::immich::valid_id(&key.asset_id)?;
        if key.scope != session.scope
            || key.provider != Provider::Immich
            || !self.visibility(key)?.iter().any(|o| {
                o.key == *key
                    && matches!(
                        o.observation,
                        Some(
                            crate::immich_visibility::ImmichVisibility::Timeline
                                | crate::immich_visibility::ImmichVisibility::Archive
                        )
                    )
            })
        {
            return Err("現在の状態を確認できません。".into());
        }
        let mut request = session.request(&format!("assets/{}", key.asset_id), "GET", None);
        let context = session
            .ordinary_content_context
            .as_ref()
            .ok_or("読み出しの許可を確認できません。")?;
        request.ordinary_content_authorization =
            Some(crate::immich::OrdinaryContentAuthorization {
                source_keys: vec![key.clone()],
                expected_revision: context.expected_revision.clone(),
                purpose: crate::immich::OrdinaryContentPurpose::VisibilityReconciliation,
            });
        let response: crate::immich::HttpResponse =
            io(self.ctx, ShellOperation::Http(request)).await?;
        self.check_content_generation(std::slice::from_ref(key))?;
        crate::immich::check_status(response.status)?;
        Ok(response.body)
    }
    #[cfg(test)]
    fn replace(&mut self, snapshot: &LibrarySnapshot, now: f64) -> Result<(), String> {
        self.check_content_generation(&[])?;
        if snapshot.access != ScanAccess::Unavailable {
            self.store_listing(snapshot, now)
                .map_err(|_| crate::session::STORAGE_ERROR)?;
            self.access.grant(snapshot);
        }
        Ok(())
    }
    fn invalidate(&mut self, provider: Provider) {
        // Not propagated: revoke clears the session roster before its catalog write, so a failed write still hides the scope.
        let _ = self.access.revoke(&self.catalog, Some(provider));
    }
    fn check_keys(&self, keys: &[AssetKey]) -> Result<Provider, String> {
        self.check_content_keys(keys)?;
        self.check_identity_keys(keys)
    }
    fn current_assets(
        &self,
        keys: &[AssetKey],
        access: CatalogAccess,
    ) -> Result<Vec<StoredAsset>, String> {
        let refresh = "選択した写真を確認できません。一覧を更新してください。";
        let first = keys.first().ok_or(refresh)?;
        let current = match first.provider {
            Provider::Apple => first.scope == self.roster.apple_scope,
            Provider::Immich => {
                self.session
                    .as_ref()
                    .is_some_and(|s| s.scope == first.scope)
                    || self
                        .roster
                        .immich_connections
                        .iter()
                        .any(|c| c.scope == first.scope)
            }
            Provider::Amazon => self.amazon_connection_for_scope(&first.scope).is_ok(),
        };
        if !current {
            return Err(refresh.into());
        }
        if !self.access.registered(first.provider, &first.scope) {
            return Err(refresh.into());
        }
        match (access, self.access.access(first.provider, &first.scope)) {
            (CatalogAccess::Full, ScanAccess::Limited | ScanAccess::Unavailable) => {
                return Err("選択した写真をフルアクセスの一覧で確認してください。".into());
            }
            (CatalogAccess::Readable, ScanAccess::Unavailable) => return Err(refresh.into()),
            _ => {}
        }
        self.catalog
            .read(|tx| {
                keys.iter()
                    .map(|k| tx.asset(k)?.ok_or(suwop_repository::StoreError::Invalid))
                    .collect()
            })
            .map_err(|_| refresh.into())
    }
    fn check_ordinary_generation(&self) -> Result<(), String> {
        self.read_io().check_ordinary()
    }
    fn check_content_generation(&self, keys: &[AssetKey]) -> Result<(), String> {
        self.read_io().check(keys)
    }
    /// Immich is the only provider whose session is established lazily.
    async fn ensure_connections(
        &mut self,
        providers: impl IntoIterator<Item = Provider>,
    ) -> Result<(), String> {
        if providers.into_iter().any(|p| p == Provider::Immich) {
            self.ensure_session().await
        } else {
            Ok(())
        }
    }
    fn display_name(&self, key: Option<&AssetKey>, name: &str) -> String {
        if key.is_some_and(|k| self.check_content_keys(std::slice::from_ref(k)).is_ok()) {
            name.into()
        } else {
            "非公開の写真".into()
        }
    }
    fn denied(&self, key: &AssetKey) -> bool {
        use suwop_repository::fences::FenceKind::{AppProtected, ImmichVisibility};
        self.denied_content.contains(key)
            || self
                .catalog
                .read(|tx| {
                    if tx.metadata_held(key, self.owned_metadata.as_deref())? {
                        return Ok(true);
                    }
                    for kind in [AppProtected, ImmichVisibility] {
                        if tx.session_held(kind, key)? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                })
                .unwrap_or(true)
    }
    fn blocked_content(&self, keys: &[AssetKey]) -> bool {
        use suwop_repository::fences::FenceKind::{
            AppProtected, AppleVisibility, ImmichVisibility, LiveHeld,
        };
        self.catalog
            .read(|tx| {
                Ok(tx.fences(keys)?.iter().any(|(_, k)| {
                    matches!(
                        k,
                        AppProtected | LiveHeld | ImmichVisibility | AppleVisibility
                    )
                }))
            })
            .unwrap_or(true)
    }
    fn check_content_keys(&self, keys: &[AssetKey]) -> Result<(), String> {
        self.check_ordinary_generation()?;
        if keys.iter().any(|key| self.denied(key)) {
            return Err("保護する写真を通常の操作から利用できません。".into());
        }
        if self.blocked_content(keys)
            || keys.iter().any(|k| {
                k.provider == Provider::Apple
                    && (k.scope != self.roster.apple_scope
                        || self.access.access(k.provider, &k.scope) == ScanAccess::Unavailable
                        || !self
                            .catalog
                            .read(|tx| tx.asset(k))
                            .ok()
                            .flatten()
                            .is_some_and(|a| a.content_visible()))
            })
        {
            return Err("Apple Photos の可視性を確認して一覧を更新してください。".into());
        }
        Ok(())
    }
    // Scope, exact set and pending-write fences also apply to newly created copies.
    fn check_key_fences<'k>(&self, keys: &'k [AssetKey]) -> Result<&'k AssetKey, String> {
        self.check_ordinary_generation()?;
        if self.blocked_content(keys) || keys.iter().any(|key| self.denied(key)) {
            return Err("保護する写真を通常の操作から利用できません。".into());
        }
        if self
            .catalog
            .read(|tx| {
                for key in keys {
                    if tx
                        .journal::<crate::editing::PendingEditPaste>(&serde_json::to_string(key)?)?
                        .is_some()
                    {
                        return Ok(true);
                    }
                }
                Ok(false)
            })
            .map_err(|_| crate::journal_store::ERROR)?
        {
            return Err(
                "編集の貼り付け結果を先に確認してください。書き込みは再送しません。".into(),
            );
        }
        self.check_apple_trash_keys(keys)?;
        self.check_visibility_keys(keys)?;
        if self
            .catalog
            .read(|tx| {
                Ok(tx
                    .fences(keys)?
                    .iter()
                    .any(|(_, kind)| *kind == suwop_repository::fences::FenceKind::TrashPending))
            })
            .map_err(|_| crate::journal_store::ERROR)?
        {
            return Err("ゴミ箱の操作結果を先に確認してください。書き込みは再送しません。".into());
        }
        let first = keys.first().ok_or("写真が選択されていません。")?;
        if keys
            .iter()
            .any(|k| k.provider != first.provider || k.scope != first.scope)
            || keys.iter().collect::<BTreeSet<_>>().len() != keys.len()
        {
            return Err("写真ライブラリまたはアカウントが一致しません。".into());
        }
        Ok(first)
    }

    fn check_identity_keys(&self, keys: &[AssetKey]) -> Result<Provider, String> {
        let first = self.check_key_fences(keys)?;
        let scope = match first.provider {
            Provider::Apple => self.roster.apple_scope.as_str(),
            Provider::Immich => self.session()?.scope.as_str(),
            Provider::Amazon => self
                .roster
                .amazon_connection
                .as_ref()
                .ok_or("Amazon Photosに接続してください。")?
                .scope
                .as_str(),
        };
        if first.scope != scope {
            return Err("写真ライブラリまたはアカウントが一致しません。".into());
        }
        Ok(first.provider)
    }
    fn set_connection_name(
        &mut self,
        destination: crate::browser::GalleryDestinationKey,
        name: &str,
    ) -> Result<String, String> {
        let connected = match destination.provider {
            Provider::Apple => false,
            Provider::Immich => self
                .roster
                .immich_connections
                .iter()
                .any(|c| c.scope == destination.scope),
            Provider::Amazon => self.amazon_connection_for_scope(&destination.scope).is_ok(),
        };
        let name = name.trim();
        if !connected || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err("接続先と表示名（60文字以内）を確認してください。".into());
        }
        let previous = self.roster.connection_names.clone();
        self.roster
            .connection_names
            .retain(|entry| entry.key != destination);
        if !name.is_empty() {
            self.roster
                .connection_names
                .push(crate::connections::ConnectionName {
                    key: destination,
                    name: name.into(),
                });
        }
        if let Err(error) = self.save_roster() {
            self.roster.connection_names = previous;
            return Err(error);
        }
        Ok("保存先の表示名を更新しました。".into())
    }

    async fn registry_for_scope(
        &self,
        provider: Provider,
        scope: &str,
    ) -> Result<Registry, String> {
        let registry = self.registry();
        match provider {
            Provider::Apple if scope == self.roster.apple_scope => Ok(registry),
            Provider::Apple => Err("Apple Photos のライブラリが一致しません。".into()),
            Provider::Immich => {
                let session = self.immich_session_for_scope(scope).await?;
                Ok(if self.injected_registry.is_some() {
                    registry
                } else {
                    registry.with_immich(ImmichBackend::new(session))
                })
            }
            Provider::Amazon => {
                let backend = self.amazon_backend_for_scope(scope)?;
                Ok(if self.injected_registry.is_some() {
                    registry
                } else {
                    registry.with_amazon(backend)
                })
            }
        }
    }

    async fn immich_record(&self, asset: &Asset) -> Result<StoredAsset, String> {
        let session = self.session()?.clone();
        ImmichBackend::new(session)
            .record(&self.read_io(), asset)
            .await
    }
    async fn export(&self, keys: &[AssetKey], name: &str) -> Result<TransferBundle, ShellFailure> {
        self.check_content_keys(keys)?;
        self.export_authorized(keys, name, crate::immich::OrdinaryContentPurpose::Read)
            .await
    }
    /// Only fresh keys returned by this operation's import may bypass catalog membership.
    /// (Amazon upload-journal reconciliation separately binds one exact journaled
    /// destination ID with the same purpose; it is not general unpublished access.)
    async fn export_readback(
        &self,
        keys: &[AssetKey],
        name: &str,
    ) -> Result<TransferBundle, String> {
        self.export_authorized(
            keys,
            name,
            crate::immich::OrdinaryContentPurpose::DestinationReadback,
        )
        .await
        .map_err(Into::into)
    }
    async fn export_authorized(
        &self,
        keys: &[AssetKey],
        name: &str,
        purpose: crate::immich::OrdinaryContentPurpose,
    ) -> Result<TransferBundle, ShellFailure> {
        let first = self.check_key_fences(keys)?;
        let provider = first.provider;
        let directory = self.directory(name)?;
        let registry = self.registry_for_scope(provider, &first.scope).await?;
        let exporter = registry
            .export(provider)
            .ok_or_else(|| registry.missing(provider, Ability::OriginalExport))?;
        let bundle = exporter
            .export(
                self.read_io(),
                ExportRequest {
                    keys,
                    directory: &directory,
                    purpose,
                },
            )
            .await?;
        // Completeness and identity of originals are checked here, in common
        // code, whichever service produced them.
        bundle.validate()?;
        if bundle.assets.iter().any(|a| !a.content_visible()) {
            return Err("読み出し中に Apple Photos の可視性が変わりました。".into());
        }
        if bundle
            .assets
            .iter()
            .map(|a| &a.key)
            .collect::<BTreeSet<_>>()
            != keys.iter().collect()
        {
            return Err("転送元の一覧が変わりました。".into());
        }
        self.check_content_generation(keys)?;
        Ok(bundle)
    }
    /// Lend the journal to one destination import, after the source fences.
    async fn import(
        &mut self,
        importer: &dyn OriginalImport,
        request: ImportRequest<'_>,
    ) -> Result<CreatedCopies, String> {
        let keys: Vec<_> = request
            .bundle
            .assets
            .iter()
            .map(|a| a.key.clone())
            .collect();
        self.check_content_generation(&keys)?;
        self.check_transfer_trash(
            &request.bundle.assets,
            Some((request.receipt.destination_provider, importer.scope())),
        )?;
        let io = self.read_io();
        importer.import(io, self, request).await
    }
    async fn copy(
        &mut self,
        keys: &[AssetKey],
        intent: TransferIntent,
        id: &str,
        now: f64,
    ) -> Result<(), String> {
        let provider = keys.first().ok_or("写真を選択してください。")?.provider;
        self.copy_to(keys, provider.other(), intent, id, now).await
    }

    async fn copy_to(
        &mut self,
        keys: &[AssetKey],
        destination: Provider,
        intent: TransferIntent,
        id: &str,
        now: f64,
    ) -> Result<(), String> {
        self.ensure_connections(keys.iter().map(|k| k.provider).chain([destination]))
            .await?;
        let provider = self.check_keys(keys)?;
        if provider == destination {
            return Err("転送元と別の保存先を選択してください。".into());
        }
        let registry = self.registry();
        let importer = registry
            .import(destination)
            .ok_or_else(|| registry.missing(destination, Ability::OriginalImport))?;
        if intent == TransferIntent::Move
            && let Some(blocker) = registry.move_blocker(provider, destination)
        {
            return Err(blocker);
        }
        self.copy_with_importer(keys, destination, importer, intent, id, now)
            .await
    }

    /// Read authority starts at one current catalog account; remote scope
    /// and credential ownership are checked again before the export.
    fn check_catalog_source<'k>(&self, keys: &'k [AssetKey]) -> Result<&'k AssetKey, String> {
        self.check_content_keys(keys)?;
        let source = self.check_key_fences(keys)?;
        let present = self.access.access(source.provider, &source.scope) != ScanAccess::Unavailable
            && self
                .catalog
                .read(|tx| {
                    for key in keys {
                        if !tx.asset(key)?.is_some_and(|a| a.content_visible()) {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                })
                .unwrap_or(false);
        if !present {
            return Err("転送元へのアクセスを確認できません。一覧を更新してください。".into());
        }
        Ok(source)
    }

    async fn copy_to_scoped(
        &mut self,
        keys: &[AssetKey],
        target: &crate::browser::GalleryDestinationKey,
        intent: TransferIntent,
        id: &str,
        now: f64,
    ) -> Result<(), String> {
        self.check_content_keys(keys)?;
        if intent == TransferIntent::Move {
            self.ensure_connections(keys.iter().map(|key| key.provider).chain([target.provider]))
                .await?;
            let provider = self.check_keys(keys)?;
            let active = self.registry();
            if let Some(error) = active.move_blocker(provider, target.provider) {
                return Err(error);
            }
            if active
                .import(target.provider)
                .is_none_or(|importer| importer.scope() != target.scope)
            {
                return Err("移動先を利用中の接続に切り替えてください。".into());
            }
        }
        let source = self.check_catalog_source(keys)?;
        if source.provider == target.provider && source.scope == target.scope {
            return Err("転送元と別の保存先を選択してください。".into());
        }
        let registry = self
            .registry_for_scope(target.provider, &target.scope)
            .await?;
        let importer = registry
            .import(target.provider)
            .filter(|importer| importer.scope() == target.scope)
            .ok_or_else(|| registry.missing(target.provider, Ability::OriginalImport))?;
        self.scoped_import = Some(target.clone());
        let result = self
            .copy_with_importer(keys, target.provider, importer, intent, id, now)
            .await;
        self.scoped_import = None;
        result
    }

    fn receipts_touching(&self, keys: &[AssetKey]) -> Result<Vec<TransferReceipt>, String> {
        self.catalog
            .read(|tx| tx.receipts_touching(keys))
            .map_err(|_| STORAGE_ERROR.into())
    }
    fn check_sources(&self, keys: &[AssetKey]) -> Result<(), String> {
        let receipts = self.receipts_touching(keys)?;
        trash_fence::uncertain_source_fence(&receipts, keys)
    }
    fn receipt_error(&self, error: suwop_repository::CommitError) -> String {
        if matches!(error, suwop_repository::CommitError::Unknown(_)) {
            self.access.mark_uncertain();
        }
        STORAGE_ERROR.into()
    }
    async fn copy_with_importer(
        &mut self,
        keys: &[AssetKey],
        destination: Provider,
        importer: &dyn OriginalImport,
        intent: TransferIntent,
        id: &str,
        now: f64,
    ) -> Result<(), String> {
        importer.admit(&*self, keys)?;
        // A saved receipt is never overwritten: its deletion safety is per ID.
        if self
            .catalog
            .read(|tx| tx.receipt(id))
            .map_err(|_| STORAGE_ERROR)?
            .is_some()
        {
            return Err(
                "同じ転送IDの記録が既にあります。新しい操作として開始してください。".into(),
            );
        }
        // A Move would later delete a source another receipt may have deleted.
        if intent == TransferIntent::Move {
            self.check_sources(keys)?;
        }
        self.workspace(id).await?;
        let mut bundle = self.export(keys, "source").await?;
        self.check_transfer_trash(&bundle.assets, Some((destination, importer.scope())))?;
        bundle.block_duplicates();
        let existing_jpeg = if let Some(plan) = self.copy_plan.take() {
            match self.verify_plan(&bundle, &plan).await? {
                auto_copy::Decision::Skip => {
                    self.copy_plan = Some(plan);
                    return Ok(());
                }
                auto_copy::Decision::Transfer(jpeg) => jpeg,
            }
        } else {
            None
        };
        // A destination preflight may outlive the Apple access it started with.
        self.check_content_generation(keys)?;
        // The reducer admits the receipt; its save must complete before import.
        let step = crate::transfer_lifecycle::start(TransferReceipt {
            id: id.into(),
            created_at: now,
            phase: TransferPhase::Copying,
            intent,
            source: bundle.assets.clone(),
            destination: Vec::new(),
            destination_provider: destination,
            destination_scope: importer.scope().into(),
            signatures: bundle.signatures(),
        })?;
        let stage = self
            .catalog
            .persist_receipt(&step.receipt, None)
            .map_err(|e| self.receipt_error(e))?;
        let rev = stage.revision();
        let created = self
            .import(
                importer,
                ImportRequest {
                    existing_jpeg: existing_jpeg.as_ref(),
                    receipt: &step.receipt,
                    stage,
                    bundle: &bundle,
                    now,
                },
            )
            .await?;
        self.finish_verified_copy(&step.receipt, &created.0, rev)
            .await
    }
    async fn finish_verified_copy(
        &self,
        receipt: &TransferReceipt,
        created: &[AssetKey],
        rev: suwop_repository::stage::RowRev,
    ) -> Result<(), String> {
        let mut verification = match self.export_readback(created, "verify").await {
            Err(error)
                if error == crate::provider::IMMICH_READ_CHANGED
                    && receipt.intent == TransferIntent::Copy
                    && receipt.destination_provider == Provider::Immich =>
            {
                // Immich can finish EXIF extraction during readback. Discard
                // the entire observation and hash a new download. Never replay
                // an import, reuse a path, or weaken a Move or source check.
                let _: Value = io(self.ctx, ShellOperation::Wait { milliseconds: 1500 }).await?;
                self.export_readback(created, "verify-settled").await?
            }
            result => result?,
        };
        let mut verified = crate::transfer_lifecycle::verify_copy(receipt, created, &verification)?;
        if self.stack_verified_pair(receipt, &mut verification).await? {
            verified = crate::transfer_lifecycle::verify_copy(receipt, created, &verification)?;
        }
        let step =
            crate::transfer_lifecycle::reduce(receipt, LifecycleEvent::CopyVerified(verified))?;
        self.catalog
            .persist_receipt_result(&step.receipt, rev)
            .map_err(|e| self.receipt_error(e))?;
        Ok(())
    }
    async fn complete_move(&mut self, id: &str, workspace: &str) -> Result<(), String> {
        let suwop_repository::journal::Versioned {
            value: receipt,
            rev,
        } = self
            .catalog
            .read(|tx| tx.receipt(id))
            .map_err(|_| STORAGE_ERROR)?
            .ok_or("移動記録がありません。")?;
        // No live attempt can exist at the start of an operation: a saved
        // DeletingSource may already have deleted and is never issued again.
        if let Some(step) = crate::transfer_lifecycle::recover(&receipt) {
            self.catalog
                .persist_receipt_result(&step.receipt, rev)
                .map_err(|e| self.receipt_error(e))?;
            return Err(
                "前回の削除結果を確認できません。自動再試行はしません。転送元を確認してください。"
                    .into(),
            );
        }
        // Copy, legacy, partial and already finished receipts stop here.
        if !receipt.move_blockers().is_empty() {
            return Err(receipt.move_blockers().join(" / "));
        }
        // Another receipt's possibly issued deletion of the same source is
        // never retried through this one. This receipt is Copied here.
        let source_keys: Vec<_> = receipt.source.iter().map(|a| a.key.clone()).collect();
        self.check_sources(&source_keys)?;
        self.ensure_connections(
            receipt
                .source
                .iter()
                .map(|a| a.key.provider)
                .chain([receipt.destination_provider]),
        )
        .await?;
        self.check_transfer_trash(
            &receipt.source,
            Some((receipt.destination_provider, &receipt.destination_scope)),
        )?;
        self.check_transfer_trash(&receipt.destination, None)?;
        let destination_keys: Vec<_> = receipt.destination.iter().map(|a| a.key.clone()).collect();
        self.catalog
            .read(|tx| {
                for key in source_keys.iter().chain(&destination_keys) {
                    if !tx.can_operate(key, true)? {
                        return Err(suwop_repository::StoreError::Invalid);
                    }
                }
                Ok(())
            })
            .map_err(|_| "写真の可視性を確認して一覧を更新してください。")?;
        let provider = self.check_keys(&source_keys)?;
        self.check_keys(&destination_keys)?;
        let registry = self.registry();
        let deleter = registry
            .deletion(provider)
            .ok_or_else(|| registry.missing(provider, Ability::SourceDeletion))?;
        self.workspace(workspace).await?;
        let mut source = self.export(&source_keys, "source").await?;
        let source = crate::transfer_lifecycle::verify_source_evidence(&receipt, &mut source)?;
        let destination = self.export(&destination_keys, "target").await?;
        raw_stack::verify_move_pairs(&receipt, &destination)?;
        let destination =
            crate::transfer_lifecycle::verify_destination_evidence(&receipt, &destination)?;
        let authority = DeletionAuthority::new(&receipt, source, destination)?;
        let step = crate::transfer_lifecycle::reduce(
            &receipt,
            LifecycleEvent::AuthorizeDeletion(authority),
        )?;
        let LifecycleEffect::PersistThenDelete(attempt) = step.effect else {
            return Err("移動の削除段階を確認できません。元データは残します。".into());
        };
        // Persist first: a failed save must never be followed by deletion.
        // An unacknowledged save stops here; the attempt is dropped unsent.
        let stage = self
            .catalog
            .persist_receipt(&step.receipt, Some(rev))
            .map_err(|e| self.receipt_error(e))?;
        let rev = stage.revision();
        let (event, error) = match deleter.delete(self.read_io(), stage, attempt).await {
            DeletionOutcome::InvalidStage => return Err(STORAGE_ERROR.into()),
            DeletionOutcome::NotSubmitted(attempt, stage, error) => {
                let next = crate::transfer_lifecycle::reduce(
                    &step.receipt,
                    LifecycleEvent::DeletionNotSubmitted(attempt),
                )?;
                self.catalog
                    .cancel_deletion(*stage, &next.receipt)
                    .map_err(|e| self.receipt_error(e))?;
                return Err(error);
            }
            DeletionOutcome::Submitted(submitted, Ok(())) => {
                (LifecycleEvent::DeletionSucceeded(submitted), None)
            }
            DeletionOutcome::Submitted(submitted, Err(_)) => (
                LifecycleEvent::DeletionUnknown(submitted),
                Some("削除結果を確認してください。自動再試行はしません。".into()),
            ),
        };
        let next = crate::transfer_lifecycle::reduce(&step.receipt, event)?;
        self.catalog
            .persist_receipt_result(&next.receipt, rev)
            .map_err(|e| self.receipt_error(e))?;
        error.map_or(Ok(()), Err)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct HashResult {
    pub sha1: String,
    pub signature: crate::domain::FileSignature,
}

fn bind_ordinary_context(
    session: &mut Session,
    generation: &std::sync::Arc<std::sync::atomic::AtomicU64>,
    expected: u64,
    revision: &str,
) {
    session.ordinary_content_guard = Some(crate::immich::OrdinarySessionGuard {
        generation: generation.clone(),
        expected,
    });
    session.ordinary_content_context = Some(crate::immich::OrdinaryContentAuthorization {
        source_keys: vec![],
        expected_revision: revision.into(),
        purpose: crate::immich::OrdinaryContentPurpose::Read,
    });
}
