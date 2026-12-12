use crate::session::STORAGE_ERROR;
use crate::{
    app::{
        AppleScanPreview, Context, Event, SavedLibrary, ShellFailure, ShellOperation, WorkflowKind,
        io,
    },
    domain::{
        AssetKey, LibrarySnapshot, Provider, ScanAccess, StoredAsset, TransferBundle,
        TransferIntent, TransferPhase, TransferReceipt,
    },
    immich::{Asset, Session},
    provider::{
        Ability, AmazonBackend, AppleBackend, CreatedCopies, DeletionOutcome, ExportRequest,
        ImmichBackend, ImportRequest, ListRequest, ListResult, Listing, OriginalImport, ReadIo,
        Registry,
    },
    transfer_lifecycle::{DeletionAuthority, LifecycleEffect, LifecycleEvent},
    transport::OrdinarySessionGuard,
};
use futures::StreamExt;
use journal::JournalChange;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
mod albums;
mod amazon;
mod apple_trash;
mod apple_visibility;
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
#[cfg(test)]
mod registry_tests;
mod reversion;
mod roster;
mod scans;
mod sharing;
mod status;
pub(crate) use status::initial_status;
pub(crate) fn metadata_event_blocked(event: &Event, catalog: &suwop_catalog::Catalog) -> bool {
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
    pub(crate) refresh_persist_issued: bool,
    pub(crate) ordinary_selected: std::sync::Arc<suwop_catalog::session::Rows>,
    pub preview_to_select: Option<AssetKey>,
    pub state: SavedLibrary,
    pub session: Option<Session>,
    pub status: String,
    pub error: Option<String>,
}
struct Runtime<'a> {
    roster: roster::Roster,
    revisions: crate::journal_store::Revisions,
    catalog: std::sync::Arc<suwop_catalog::Catalog>,
    access: crate::session::SessionAccess,
    refresh_persist_issued: bool,
    records: Box<crate::journal_store::OperationRows>,
    owned_metadata: Option<String>,
    ordinary_selected: std::sync::Arc<suwop_catalog::session::Rows>,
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
    state: SavedLibrary,
    session: Option<Session>,
    workspace: Option<String>,
    editing_token: Option<String>,
    scoped_import: Option<crate::browser::GalleryDestinationKey>,
    /// Abilities installed in place of the real services (test seam).
    injected_registry: Option<Registry>,
}

/// Standalone contract runners have no concurrent Apple observer.
pub async fn run(
    ctx: &Context,
    event: Event,
    state: SavedLibrary,
    session: Option<Session>,
) -> Outcome {
    run_observed(ctx, event, state, session, std::sync::Arc::default()).await
}

pub async fn run_observed(
    ctx: &Context,
    event: Event,
    state: SavedLibrary,
    session: Option<Session>,
    apple_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Outcome {
    run_guarded(
        ctx,
        event,
        state,
        session,
        apple_generation,
        BTreeSet::new(),
        std::sync::Arc::default(),
    )
    .await
}

pub async fn run_guarded(
    ctx: &Context,
    event: Event,
    state: SavedLibrary,
    session: Option<Session>,
    apple_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    denied_content: BTreeSet<AssetKey>,
    ordinary_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Outcome {
    run_in_library(
        ctx,
        event,
        Library {
            catalog: crate::session::temporary_catalog(),
            access: crate::session::SessionAccess::default(),
            state,
            session,
        },
        apple_generation,
        denied_content,
        ordinary_generation,
    )
    .await
}

pub(crate) struct Library {
    pub catalog: std::sync::Arc<suwop_catalog::Catalog>,
    pub access: crate::session::SessionAccess,
    pub state: SavedLibrary,
    pub session: Option<Session>,
}

pub(crate) async fn run_in_library(
    ctx: &Context,
    event: Event,
    Library {
        catalog,
        access,
        state,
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
    let ready = state.schema_version == crate::immich_live_writes::CURRENT_SCHEMA_VERSION;
    let mut runtime = Runtime {
        roster: roster::Roster::default(),
        revisions: crate::journal_store::Revisions::default(),
        catalog,
        access,
        refresh_persist_issued: false,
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
        state,
        session,
        workspace: None,
        editing_token: None,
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
            refresh_persist_issued: runtime.refresh_persist_issued,
            ordinary_selected: runtime.ordinary_selected,
            preview_to_select: runtime.preferred_preview,
            state: runtime.state,
            session: runtime.session,
            status,
            error: None,
        },
        Err(error) => Outcome {
            refresh_persist_issued: runtime.refresh_persist_issued,
            ordinary_selected: std::sync::Arc::default(),
            preview_to_select: runtime.preferred_preview,
            state: runtime.state,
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
        self.revisions
            .load_event(&self.catalog, &mut self.records, &event)
            .map_err(|_| crate::journal_store::ERROR)?;
        self.execute(event).await
    }

    async fn initialize(&mut self, scope: String) -> Result<String, String> {
        self.access.revoke(&self.catalog, None)?;
        let raw: Value = io(self.ctx, ShellOperation::ReadState).await?;
        let mut initial = if raw.is_null() {
            SavedLibrary {
                schema_version: crate::immich_live_writes::CURRENT_SCHEMA_VERSION,
                apple_scope: scope.clone(),
                ..SavedLibrary::default()
            }
        } else {
            migrate(raw)?
        };
        let retired = std::mem::take(&mut initial.retired_credentials);
        self.state = initial;
        self.catalog
            .write(|tx| {
                if tx.read().kv::<String>("apple.scope")?.is_none() {
                    tx.put_kv("apple.scope", &scope, None)?;
                }
                Ok(())
            })
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        self.load_roster()?;
        self.state.albums.clear();
        self.state.trash = None;
        crate::journal_store::strip(&mut self.state);
        for s in &mut self.state.snapshots {
            s.access = ScanAccess::Unavailable;
        }
        self.invalidate_amazon();
        self.recover_imports().await?;
        self.records.external_imports.clear();
        for account in retired {
            self.remove_unused_immich_credential(account).await;
        }
        self.persist().await?;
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
            Event::HideApple { keys, id } => {
                Box::pin(async move { self.hide_apple(&keys, &id).await })
            }
            Event::UnhideApple { record_id, id } => {
                Box::pin(async move { self.unhide_apple(&record_id, &id).await })
            }
            Event::InspectAppleVisibility { record_id } => {
                Box::pin(async move { self.inspect_visibility_record(&record_id).await })
            }
            Event::Refresh { permission, now } => Box::pin(async move {
                self.refresh(permission, now).await?;
                Ok("一覧を更新しました。".into())
            }),
            event @ (Event::Configure { .. }
            | Event::Disconnect
            | Event::AddImmichConnection { .. }
            | Event::ActivateImmichConnection { .. }
            | Event::DisconnectImmichConnection { .. }
            | Event::SetConnectionName { .. }
            | Event::CopyToConnection { .. }) => self.execute_scoped_connection_event(event),
            Event::Index { id } => Box::pin(async move { self.index(&id).await }),
            Event::ForgetUploadRecord { key } => {
                Box::pin(async move { self.forget_upload_record(&key).await })
            }
            Event::ForgetUploadIntent { scope, token } => {
                Box::pin(async move { self.forget_upload_intent(&scope, &token).await })
            }
            Event::SetFavorite {
                keys,
                value,
                expected_apple,
            } => Box::pin(async move { self.favorite(&keys, value, &expected_apple).await }),
            event @ (Event::EditMetadata { .. }
            | Event::InspectMetadata { .. }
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
            Event::TrashApple { keys, id } => {
                Box::pin(async move { self.trash_apple(&keys, &id).await })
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
            .write(|tx| {
                for asset in fresh {
                    let scope = tx.scope(asset.key.provider, &asset.key.scope)?;
                    tx.upsert_assets(
                        scope,
                        std::slice::from_ref(asset),
                        suwop_catalog::Upsert::Verified,
                    )?;
                }
                Ok(())
            })
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        Ok(())
    }
    fn replace_records(&mut self, fresh: Vec<StoredAsset>) {
        for record in fresh {
            for snapshot in &mut self.state.snapshots {
                if let Some(old) = snapshot.assets.iter_mut().find(|a| a.key == record.key) {
                    *old = record.clone();
                }
            }
        }
    }
    fn invalidate_key_accounts(&mut self, keys: &[AssetKey]) {
        for k in keys {
            self.access.invalidate_scope(k.provider, &k.scope);
        }
        for snapshot in &mut self.state.snapshots {
            if keys
                .iter()
                .any(|key| key.provider == snapshot.provider && key.scope == snapshot.scope)
            {
                snapshot.access = ScanAccess::Unavailable;
            }
        }
    }
    async fn finish_verified_write(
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
                self.replace_records(fresh);
                if matches!(write, VerifiedWrite::AppleReversion)
                    && self.read_io().check_apple().is_err()
                {
                    invalidate(self);
                }
                if let Err(error) = self.persist().await {
                    invalidate(self);
                    return Err(error);
                }
                Ok(())
            }
            Err(error) => {
                // A lost response may follow a committed write, so do not retry.
                invalidate(self);
                self.persist().await?;
                Err(error)
            }
        }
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
                match self
                    .export(std::slice::from_ref(key), &format!("index-{n}"))
                    .await
                {
                    Ok(bundle) => {
                        self.store_records(&bundle.assets)?;
                        self.replace_records(bundle.assets);
                    }
                    Err(error @ ShellFailure::Cancelled) => {
                        self.persist_with_progress(true).await?;
                        return Err(error.into());
                    }
                    Err(_) => failures += 1,
                }
                if n % 20 == 0 {
                    self.persist_with_progress(true).await?;
                }
                n += 1;
            }
        }
        self.persist_with_progress(true).await?;
        Ok(format!("原本の照合が完了しました（失敗 {failures} 件）。"))
    }
    fn shell_state(&self) -> SavedLibrary {
        let mut s = self.state.clone();
        crate::journal_store::strip(&mut s);
        s.apple_scope.clear();
        s.edit_clipboard = None;
        s.albums.clear();
        s.trash = None;
        s.connection = None;
        s.immich_connections.clear();
        s.amazon_connection = None;
        s.amazon_connections.clear();
        s.connection_names.clear();
        s
    }
    fn save_row<R: suwop_catalog::journal::JournalRecord>(
        &mut self,
        r: &R,
        native: bool,
        assets: &[StoredAsset],
    ) -> Result<(), String> {
        self.revisions
            .save(&self.catalog, r, native, assets)
            .map_err(|e| crate::journal_store::failure(&self.access, e))
    }
    async fn persist(&self) -> Result<(), String> {
        self.persist_with_progress(false).await
    }
    async fn persist_with_progress(&self, clear_count_progress: bool) -> Result<(), String> {
        let _: Value = io(self.ctx, ShellOperation::Persist(self.shell_state())).await?;
        self.publish_progress("記録を保存しました。", clear_count_progress);
        Ok(())
    }
    fn progress(&self, status: &str) {
        self.publish_progress(status, false);
    }
    fn publish_progress(&self, status: &str, clear_count_progress: bool) {
        let mut state = self.state.clone();
        state.external_imports.clear();
        state.metadata_operations.clear();
        self.ctx.send_event(Event::Progress {
            state,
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
    async fn list_apple(
        &self,
        permission: bool,
        now: f64,
        preview_limit: Option<u32>,
    ) -> Result<Option<Listing>, String> {
        let registry = self.registry();
        let apple = registry
            .listing(Provider::Apple)
            .ok_or_else(|| registry.missing(Provider::Apple, Ability::Listing))?;
        let first = apple
            .list(
                self.read_io(),
                ListRequest {
                    permission,
                    preview_limit,
                    now,
                },
            )
            .await;
        match first {
            Ok(ListResult::Complete(listing)) => return Ok(Some(listing)),
            Ok(ListResult::Deferred) => return Ok(None),
            Err(error @ ShellFailure::Cancelled) => return Err(error.into()),
            Err(error @ ShellFailure::Failed(_)) if preview_limit.is_none() => {
                return Err(error.into());
            }
            Err(ShellFailure::Failed(_)) => {}
            Ok(ListResult::Preview(mut snapshot)) => {
                if self.read_io().check_apple().is_err() {
                    return Ok(None);
                }
                self.check_content_generation(&[])?;
                if preview_limit.is_some_and(|limit| snapshot.assets.len() <= limit as usize)
                    && snapshot.provider == Provider::Apple
                    && snapshot.scope == self.roster.apple_scope
                    && snapshot.assets.iter().all(|asset| {
                        asset.key.provider == Provider::Apple && asset.key.scope == snapshot.scope
                    })
                    && matches!(snapshot.access, ScanAccess::Full | ScanAccess::Limited)
                {
                    snapshot.access = ScanAccess::Limited;
                    self.ctx.send_event(Event::AppleScanPreview {
                        preview: Some(AppleScanPreview {
                            snapshot,
                            apple_generation: self.started_generation,
                            ordinary_generation: self.started_ordinary_generation,
                        }),
                    });
                }
            }
        }
        if self.read_io().check_apple().is_err() {
            return Ok(None);
        }
        self.ctx.send_event(Event::FetchProgress {
            status: "Apple Photos の一覧を引き続き確認中…".into(),
        });
        // An unavailable or failed preview can still be followed by a normal
        // scan. Only the first effect may ask the user for access.
        let result = apple
            .list(
                self.read_io(),
                ListRequest {
                    permission: false,
                    preview_limit: None,
                    now,
                },
            )
            .await;
        self.ctx
            .send_event(Event::AppleScanPreview { preview: None });
        match result {
            Ok(ListResult::Complete(listing)) => Ok(Some(listing)),
            Ok(ListResult::Deferred) => Ok(None),
            Ok(ListResult::Preview(_)) => Err("Apple Photos の一覧を完了できませんでした。".into()),
            Err(error) => Err(error.into()),
        }
    }
    async fn refresh(&mut self, permission: bool, now: f64) -> Result<(), String> {
        self.check_content_generation(&[])?;
        self.begin_refresh()?;
        let mut errors = Vec::new();
        self.ctx.send_event(Event::FetchProgress {
            status: "Apple Photos の一覧を確認中…".into(),
        });
        let needs_preview = self
            .access
            .access(Provider::Apple, &self.roster.apple_scope)
            == ScanAccess::Unavailable;
        match self
            .list_apple(permission, now, needs_preview.then_some(32))
            .await
        {
            Ok(Some(listing)) if self.read_io().check_apple().is_ok() => {
                let (mut snapshot, _) = listing.into_snapshot();
                // Reuse hashes only for the exact same revision and resource inventory.
                for asset in &mut snapshot.assets {
                    if let Some(old) = self
                        .catalog
                        .read(|tx| tx.asset(&asset.key))
                        .map_err(|_| crate::session::STORAGE_ERROR)?
                        .filter(|old| old.revision == asset.revision)
                    {
                        for resource in &mut asset.resources {
                            if let Some(cached) = old.resources.iter().find(|r| {
                                r.id == resource.id
                                    && r.name == resource.name
                                    && r.role == resource.role
                            }) {
                                resource.sha1.clone_from(&cached.sha1);
                                resource.bytes = cached.bytes;
                            }
                        }
                    }
                }
                if snapshot.provider != Provider::Apple || snapshot.scope != self.roster.apple_scope
                {
                    return Err(crate::session::STORAGE_ERROR.into());
                }
                self.replace(snapshot, now)?;
                if needs_preview {
                    self.check_content_generation(&[])?;
                    self.progress("Apple Photos の一覧を取得しました。");
                }
            }
            Ok(_) => self.invalidate(Provider::Apple),
            Err(e) => {
                self.invalidate(Provider::Apple);
                errors.push(e);
            }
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
        if self.read_io().check_apple().is_err() {
            self.invalidate(Provider::Apple);
        }
        self.ctx.send_event(Event::FetchProgress {
            status: "取得したカタログを保存中…".into(),
        });
        self.refresh_persist_issued = true;
        let _: Value = io(self.ctx, ShellOperation::Persist(self.shell_state())).await?;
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
        if !scopes.is_empty() {
            self.forget_unregistered_immich_catalogs(&scopes);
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
        {
            match session.list(self.ctx, now).await {
                Ok(assets) => {
                    let by_id: BTreeMap<_, _> = assets.iter().map(|a| (&a.id, a)).collect();
                    let mut records = Vec::new();
                    let total = assets.len();
                    self.ctx.send_event(Event::FetchProgress {
                        status: format!("Immich の詳細を取得中: 0 / {total} 件"),
                    });
                    // Bound native requests; publish verified subsets as Limited so
                    // incomplete enumeration never authorizes a Move.
                    // Do not clone the previous full remote catalog at every
                    // publication only to discard it again. Keep failure recovery
                    // in self.state and clone a remote-free base for partial views.
                    let mut partial_base = self.state.clone();
                    partial_base
                        .snapshots
                        .retain(|s| s.provider != Provider::Immich || s.scope != session.scope);
                    let proofs = self.ordinary_selected.clone();
                    let mut completed = 0;
                    let pending: Vec<_> = assets
                        .iter()
                        .map(|asset| self.refresh_immich_record(session, asset, &by_id))
                        .collect();
                    let mut hydration = futures::stream::iter(pending).buffer_unordered(32);
                    let mut failure = None;
                    while let Some(result) = hydration.next().await {
                        let result = self.check_content_generation(&[]).and(result);
                        let record = match result {
                            Ok(record) => record,
                            Err(error) => {
                                failure = Some(error);
                                break;
                            }
                        };
                        completed += 1;
                        if let Some((record, proof)) = record {
                            records.push(record);
                            if let Some(proof) = proof {
                                proofs
                                    .put(&proof.proof_id, &proof)
                                    .map_err(|_| crate::journal_store::ERROR)?;
                            }
                        }
                        // Publish the first batch promptly, then amortize full-view work.
                        // The canonical workflow state stays private until completion.
                        if completed == 32 || completed % 512 == 0 {
                            let mut partial = partial_base.clone();
                            partial.snapshots.push(LibrarySnapshot {
                                provider: Provider::Immich,
                                scope: session.scope.clone(),
                                assets: records.clone(),
                                access: ScanAccess::Limited,
                                scanned_at: Some(now),
                            });
                            self.ctx.send_event(Event::Progress {
                                state: partial,
                                // A session this workflow established changes the
                                // ordinary revision that its in-flight reads carry.
                                session: (self.session_published
                                    && self
                                        .session
                                        .as_ref()
                                        .is_some_and(|active| active.scope == session.scope))
                                .then(|| session.clone()),
                                status: "取得済みの写真を表示しています。".into(),
                                clear_count_progress: false,
                            });
                        }
                        if completed % 32 == 0 || completed == total {
                            self.ctx.send_event(Event::FetchProgress {
                                status: format!("Immich の詳細を取得中: {completed} / {total} 件"),
                            });
                        }
                    }
                    drop(hydration);
                    if let Some(error) = failure {
                        return Err(error);
                    }
                    self.check_content_generation(&[])?;
                    self.replace(
                        LibrarySnapshot {
                            provider: Provider::Immich,
                            scope: session.scope.clone(),
                            assets: records,
                            access: ScanAccess::Full,
                            scanned_at: Some(now),
                        },
                        now,
                    )?;
                }
                Err(e) => {
                    self.invalidate_immich_scope(&session.scope);
                    errors.push(e);
                }
            }
        }
        Ok(())
    }
    async fn refresh_immich_record(
        &self,
        session: &Session,
        asset: &Asset,
        by_id: &BTreeMap<&String, &Asset>,
    ) -> Result<
        Option<(
            StoredAsset,
            Option<crate::ordinary_selected::VerifiedPresentation>,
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
                .map(|proof| (proof.asset.clone(), Some(proof))));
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
        let companion = asset
            .live_photo_video_id
            .as_ref()
            .and_then(|id| by_id.get(id).copied());
        let record =
            crate::provider::hydrate_immich(session, &self.read_io(), asset, companion).await?;
        Ok(Some((record, None)))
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
                            suwop_catalog::fences::FenceKind::AppProtected
                                | suwop_catalog::fences::FenceKind::LiveHeld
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
    fn replace(&mut self, snapshot: LibrarySnapshot, now: f64) -> Result<(), String> {
        self.check_content_generation(&[])?;
        if snapshot.access != ScanAccess::Unavailable {
            self.store_listing(&snapshot, now)
                .map_err(|_| crate::session::STORAGE_ERROR)?;
            self.access.grant(&snapshot);
        }
        self.state
            .snapshots
            .retain(|s| s.provider != snapshot.provider || s.scope != snapshot.scope);
        self.state.snapshots.push(snapshot);
        Ok(())
    }
    fn invalidate(&mut self, provider: Provider) {
        // Not propagated: revoke clears the session roster before its catalog write, so a failed write still hides the scope.
        let _ = self.access.revoke(&self.catalog, Some(provider));
        for s in self
            .state
            .snapshots
            .iter_mut()
            .filter(|s| s.provider == provider)
        {
            s.access = ScanAccess::Unavailable;
        }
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
                    .map(|k| tx.asset(k)?.ok_or(suwop_catalog::StoreError::Invalid))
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
        use suwop_catalog::fences::FenceKind::{AppProtected, ImmichVisibility};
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
        use suwop_catalog::fences::FenceKind::{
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
                    .any(|(_, kind)| *kind == suwop_catalog::fences::FenceKind::TrashPending))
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
    /// Verified copies are published as a Limited view: their own originals
    /// were read back, but concurrent catalog membership was not.
    fn publish_copies(
        &mut self,
        provider: Provider,
        scope: &str,
        assets: &[StoredAsset],
        now: f64,
    ) {
        if let Some(snapshot) = self
            .state
            .snapshots
            .iter_mut()
            .find(|s| s.provider == provider && s.scope == scope)
        {
            for asset in assets {
                snapshot.assets.retain(|a| a.key != asset.key);
                snapshot.assets.push(asset.clone());
            }
            snapshot.access = ScanAccess::Limited;
        } else {
            self.state.snapshots.push(LibrarySnapshot {
                provider,
                scope: scope.into(),
                assets: assets.to_vec(),
                access: ScanAccess::Limited,
                scanned_at: Some(now),
            });
        }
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
    fn receipt_error(&self, error: suwop_catalog::CommitError) -> String {
        if matches!(error, suwop_catalog::CommitError::Unknown(_)) {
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
                    receipt: &step.receipt,
                    stage,
                    bundle: &bundle,
                    now,
                },
            )
            .await?;
        let verification = self.export_readback(&created.0, "verify").await?;
        let verified =
            crate::transfer_lifecycle::verify_copy(&step.receipt, &created.0, &verification)?;
        let step = crate::transfer_lifecycle::reduce(
            &step.receipt,
            LifecycleEvent::CopyVerified(verified),
        )?;
        self.catalog
            .persist_receipt_result(&step.receipt, rev)
            .map_err(|e| self.receipt_error(e))?;
        self.replace_records(bundle.assets);
        if importer.publishes_copies() {
            self.publish_copies(destination, importer.scope(), &verification.assets, now);
        }
        Ok(())
    }
    async fn complete_move(&mut self, id: &str, workspace: &str) -> Result<(), String> {
        let suwop_catalog::journal::Versioned {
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
                        return Err(suwop_catalog::StoreError::Invalid);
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

pub fn migrate(mut raw: Value) -> Result<SavedLibrary, String> {
    let version = raw["schemaVersion"]
        .as_u64()
        .ok_or("カタログ形式が不正です。既存ファイルは変更しません。")?;
    if !(1..=u64::from(crate::immich_live_writes::CURRENT_SCHEMA_VERSION)).contains(&version) {
        return Err("未対応のカタログ形式です。既存ファイルは変更しません。".into());
    }
    crate::metadata::migrate_journal(&mut raw, version)?;
    if version < 11 {
        if raw
            .get("externalImports")
            .is_some_and(|value| !value.is_null())
        {
            return Err(
                "旧形式に未対応の取り込み記録があります。既存ファイルは変更しません。".into(),
            );
        }
        raw["externalImports"] = serde_json::json!([]);
    } else if !raw.get("externalImports").is_some_and(Value::is_array) {
        return Err("取り込み記録の構成が不正です。既存ファイルは変更しません。".into());
    }
    let live_fields = [
        "immichLiveOperations",
        "immichLiveUnstartedClosures",
        "immichLiveLegacyReconciliations",
    ];
    let live_since = u64::from(crate::immich_live_writes::LIVE_JOURNAL_SCHEMA_VERSION);
    if version < live_since
        && live_fields
            .iter()
            .any(|field| raw.get(field).is_some_and(|v| !v.is_null()))
    {
        return Err(
            "旧形式に未対応の Live 変更記録があります。既存ファイルは変更しません。".into(),
        );
    }
    for field in live_fields {
        if version < live_since {
            raw[field] = serde_json::json!([]);
        } else if !raw.get(field).is_some_and(Value::is_array) {
            return Err("Live 変更記録の構成が不正です。既存ファイルは変更しません。".into());
        }
    }
    if version == 1 {
        convert_dates(&mut raw);
        raw["schemaVersion"] = Value::from(2);
        if let Some(receipts) = raw["receipts"].as_array_mut() {
            for r in receipts {
                r["intent"] = Value::from("copy");
            }
        }
    }
    if version < 7
        && raw["immichVisibilityOperations"]
            .as_array()
            .is_some_and(|ops| {
                ops.iter()
                    .any(|o| o.get("kind").is_some_and(|k| k != "lockedTransition"))
            })
    {
        return Err("旧形式に未対応の操作があります。既存ファイルは変更しません。".into());
    }
    if version < 8
        && raw["immichVisibilityOperations"]
            .as_array()
            .is_some_and(|ops| {
                ops.iter().any(|op| {
                    op.get("selectedObservation")
                        .is_some_and(|value| !value.is_null())
                })
            })
    {
        return Err("旧形式に未対応の観測があります。既存ファイルは変更しません。".into());
    }
    if version < 12 {
        migrate_connection_roster(&mut raw);
    }
    raw["schemaVersion"] = Value::from(crate::immich_live_writes::CURRENT_SCHEMA_VERSION);
    let state: SavedLibrary = serde_json::from_value(raw)
        .map_err(|_| "カタログを読み出せません。既存ファイルは変更しません。".to_owned())?;
    let mut ids = BTreeSet::new();
    for op in &state.apple_visibility_operations {
        crate::apple_visibility::validate_operation(op, &state.apple_scope)?;
        if !ids.insert(&op.id) {
            return Err("非表示の操作 UUID が重複しています。".into());
        }
    }
    for operation in &state.immich_visibility_operations {
        crate::immich_visibility::validate_operation(operation)?;
        if !ids.insert(&operation.id) {
            return Err("非表示の操作 UUID が重複しています。".into());
        }
    }
    crate::protection::validate_membership(&state)?;
    crate::immich_live_writes::validate_library(&state)?;
    crate::connections::validate(&state)?;
    Ok(state)
}

/// The old Immich settings carry no account identity, so the user reconnects.
/// Catalogs stay; unregistered scopes are forgotten on the next refresh.
fn migrate_connection_roster(raw: &mut Value) {
    let retired: Vec<&str> = raw
        .get("connection")
        .and_then(|connection| connection.get("credentialID"))
        .and_then(Value::as_str)
        .into_iter()
        .collect();
    raw["retiredCredentials"] = serde_json::json!(retired);
    raw["connection"] = Value::Null;
    raw["immichConnections"] = serde_json::json!([]);
    raw["connectionNames"] = serde_json::json!([]);
    raw["amazonConnections"] = match raw.get("amazonConnection") {
        Some(connection) if !connection.is_null() => serde_json::json!([connection]),
        _ => serde_json::json!([]),
    };
}
fn convert_dates(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if ["createdAt", "capturedAt", "modifiedAt", "scannedAt"].contains(&key.as_str()) {
                    if let Some(old) = value.as_f64() {
                        *value = Value::from(old + 978_307_200.0);
                    }
                } else {
                    convert_dates(value);
                }
            }
        }
        Value::Array(array) => {
            for v in array {
                convert_dates(v);
            }
        }
        _ => {}
    }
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
