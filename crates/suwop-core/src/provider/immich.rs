//! Immich through its REST API. Originals are hashed after download and the
//! asset revision is re-read, so a concurrent change never becomes evidence.
use futures::future::BoxFuture;

use super::{
    AlbumCreator, AlbumEditor, AlbumReader, CatalogListing, CreatedCopies, DeletionOutcome,
    ExportRequest, FavoriteWrite, ImportRequest, ImportWindow, Io, ListRequest, MetadataWrite,
    OriginalExport, OriginalImport, ReadIo, SourceDeletion, submit_deletion,
};
use crate::{
    albums::{AlbumAction, AlbumEdit, AlbumKey, AlbumPermissions, AlbumSnapshot, StoredAlbum},
    app::{ShellFailure, ShellOperation, io_with_failure},
    domain::{
        AssetKey, Provider, ScanAccess, StoredAsset, TransferBundle, TransferFile, allow_deletion,
    },
    immich::{Asset, Session},
    metadata::MetadataChange,
    transfer_lifecycle::DeletionAttempt,
    transport::OrdinaryContentPurpose,
    workflow::HashResult,
};

pub(crate) const CHANGED: &str = "読み出し中に写真が変更されました。";

/// Hydrate one freshly enumerated owned asset: its sidecar inventory and
/// stack membership, bound to the operation's access epoch. Its keywords come
/// along when the details were read.
pub(crate) async fn hydrate(
    session: &Session,
    io: &ReadIo<'_>,
    asset: &Asset,
) -> Result<(StoredAsset, Option<Vec<String>>), String> {
    let files = if session.version.uses_cursor() {
        session.files(io.ctx(), &asset.id).await.ok()
    } else {
        None
    };
    io.check(&[])?;
    let mut hydrated = asset.clone();
    let keywords = session.read_details(io.ctx(), &mut hydrated).await;
    io.check(&[])?;
    let mut record = hydrated.record(&session.scope, None, files.as_deref());
    // Immich 2.7 excludes hidden motion assets from full-sync. Read only
    // metadata for the exact companion referenced by this visible parent.
    // It never becomes a separate catalog entry or an independent grant.
    if session.version.major == 2
        && session.version.minor == 7
        && asset.media_type == "IMAGE"
        && !asset.is_offline
        && !asset.is_trashed
        && matches!(asset.visibility.as_deref(), Some("timeline" | "archive"))
        && let Some(id) = asset.live_photo_video_id.as_deref()
        && id != asset.id
    {
        let mut linked = session.clone();
        if let Some(context) = &mut linked.ordinary_content_context {
            context.source_keys = vec![record.key.clone()];
        }
        let motion = linked.asset(io.ctx(), id).await;
        io.check(&[])?;
        session.check_content_guard()?;
        if let Ok(video) = motion
            && video.media_type == "VIDEO"
            && video.visibility.as_deref() == Some("hidden")
            && !video.is_offline
            && video.live_photo_video_id.is_none()
            && crate::domain::normalize_sha1(Some(&video.checksum)).is_some()
        {
            hydrated.complete_live(&mut record, &video);
        }
    }
    Ok((record, keywords))
}

pub(crate) struct ImmichBackend {
    pub(super) session: Session,
}

impl ImmichBackend {
    /// The session already carries this operation's ordinary-access context.
    pub(crate) fn new(session: Session) -> Self {
        Self { session }
    }

    pub(super) fn key(&self, id: &str) -> AssetKey {
        AssetKey {
            provider: Provider::Immich,
            scope: self.session.scope.clone(),
            asset_id: id.into(),
        }
    }

    fn session_for(&self, keys: &[AssetKey], purpose: OrdinaryContentPurpose) -> Session {
        let mut session = self.session.clone();
        if let Some(context) = &mut session.ordinary_content_context {
            context.source_keys = keys.to_vec();
            context.purpose = purpose;
        }
        session
    }

    /// One owned asset with its Live companion and sidecar inventory.
    pub(crate) async fn record(
        &self,
        io: &ReadIo<'_>,
        asset: &Asset,
    ) -> Result<StoredAsset, String> {
        let mut session = self.session.clone();
        if let Some(context) = &mut session.ordinary_content_context {
            context.source_keys = vec![self.key(&asset.id)];
        }
        let companion = match &asset.live_photo_video_id {
            Some(id) => Some(session.asset(io.ctx(), id).await?),
            None => None,
        };
        let files = if session.version.uses_cursor() {
            session.files(io.ctx(), &asset.id).await.ok()
        } else {
            None
        };
        Ok(asset.record(&session.scope, companion.as_ref(), files.as_deref()))
    }

    async fn export_originals(
        &self,
        io: &ReadIo<'_>,
        request: ExportRequest<'_>,
    ) -> Result<TransferBundle, ShellFailure> {
        let backend = Self::new(self.session_for(request.keys, request.purpose));
        let session = &backend.session;
        let mut assets = Vec::new();
        let mut files = Vec::new();
        for (n, key) in request.keys.iter().enumerate() {
            let native = session.asset(io.ctx(), &key.asset_id).await?;
            let mut record = backend.record(io, &native).await?;
            for (i, resource) in record
                .resources
                .iter_mut()
                .enumerate()
                .filter(|(_, r)| r.role.is_original())
            {
                let path = format!("{}/{n}-{i}", request.directory);
                session
                    .download(io.ctx(), &resource.id, &path, resource.bytes)
                    .await?;
                let hash: HashResult =
                    io_with_failure(io.ctx(), ShellOperation::HashFile { path: path.clone() })
                        .await?;
                if Some(&hash.sha1) != resource.sha1.as_ref() {
                    return Err("Immich の原本とチェックサムが一致しません。".into());
                }
                resource.bytes = Some(hash.signature.bytes);
                files.push(TransferFile {
                    resource: resource.clone(),
                    path,
                    signature: hash.signature,
                });
            }
            let mut after = session.asset(io.ctx(), &key.asset_id).await?;
            if native.updated_at != after.updated_at || native.checksum != after.checksum {
                if !matches!(request.purpose, OrdinaryContentPurpose::DestinationReadback) {
                    return Err(CHANGED.into());
                }
                // Extraction and preview jobs advance updatedAt on new uploads.
                // Retain the hashed bytes only if every other field agrees and
                // the destination settles. Never retry a write or a Move source.
                let mut expected = native;
                let mut settled = false;
                for _ in 0..3 {
                    expected.updated_at.clone_from(&after.updated_at);
                    if expected != after {
                        return Err(CHANGED.into());
                    }
                    io.check(request.keys)?;
                    let _: serde_json::Value =
                        io_with_failure(io.ctx(), ShellOperation::Wait { milliseconds: 250 })
                            .await?;
                    after = session.asset(io.ctx(), &key.asset_id).await?;
                    if after == expected {
                        settled = true;
                        break;
                    }
                }
                if !settled {
                    return Err(CHANGED.into());
                }
                let fresh = backend.record(io, &after).await?;
                record.revision = fresh.revision;
                record.immich_parent_revision = fresh.immich_parent_revision;
            }
            assets.push(record);
        }
        Ok(TransferBundle { assets, files })
    }

    /// Re-read every source right before deletion; drift stops before DELETE.
    async fn recheck_sources(
        &self,
        io: &ReadIo<'_>,
        sources: &[StoredAsset],
    ) -> Result<(), String> {
        for saved in sources {
            let native = self.session.asset(io.ctx(), &saved.key.asset_id).await?;
            let current = self.record(io, &native).await?;
            allow_deletion(std::slice::from_ref(&current))?;
            if current.revision != saved.revision {
                return Err("削除直前に写真の状態が変わりました。".into());
            }
        }
        Ok(())
    }

    async fn delete_sources(
        &self,
        io: &ReadIo<'_>,
        stage: suwop_repository::stage::DurableStage,
        attempt: DeletionAttempt,
    ) -> DeletionOutcome {
        if let Err(error) = self.recheck_sources(io, attempt.sources()).await {
            return DeletionOutcome::NotSubmitted(attempt, Box::new(stage), error);
        }
        let ids: Vec<_> = attempt
            .sources()
            .iter()
            .map(|a| a.key.asset_id.clone())
            .collect();
        // Every source and destination epoch, including an Apple destination
        // that changed while the re-reads above were awaiting.
        let submitted = match submit_deletion(io, stage, attempt) {
            Ok(submitted) => submitted,
            Err(outcome) => return outcome,
        };
        // No await between the epoch check and the DELETE request.
        let result = self.session.trash_move(io.ctx(), &ids).await;
        DeletionOutcome::Submitted(submitted, result)
    }

    async fn read_owned_albums(&self, io: &ReadIo<'_>) -> Result<AlbumSnapshot, String> {
        let session = &self.session;
        let mut albums = Vec::new();
        let mut collections = Vec::new();
        for album in session
            .albums(io.ctx())
            .await?
            .into_iter()
            .filter(|a| a.readable_by(&session.user_id))
        {
            let owned = album.owned_by(&session.user_id);
            let key = AlbumKey {
                provider: Provider::Immich,
                scope: session.scope.clone(),
                album_id: album.id.clone(),
            };
            collections.push(crate::albums::StoredCollection {
                key: key.clone(), title: album.album_name.clone(),
                kind: if album.shared || !owned { crate::albums::CollectionKind::Shared } else { crate::albums::CollectionKind::Album },
                parent: None, children: Vec::new(),
                abilities: if owned { vec![crate::albums::CollectionAbility::DateOrder] } else { Vec::new() },
                date_order: album.order,
                explanation: Some(if owned { "Immich は撮影日時の昇順・降順を保存できます。任意順・フォルダーは公開APIに対応していません。Apple Photos のフォルダーを利用できます。" } else { "共有アルバムは閲覧のみです。他の所有者の写真は Immich で開いてください。写真の所有権は変更しません。" }.into()),
                external_url: Some(format!("{}/albums/{}", session.endpoint.trim_end_matches("/api"), album.id)),
            });
            let members = session
                .album_members(io.ctx(), &album.id)
                .await?
                .into_iter()
                .map(|a| self.key(&a.id))
                .collect();
            albums.push(StoredAlbum {
                key: AlbumKey {
                    provider: Provider::Immich,
                    scope: session.scope.clone(),
                    album_id: album.id,
                },
                title: album.album_name,
                members,
                permissions: AlbumPermissions {
                    add: owned,
                    remove: owned,
                    rename: owned,
                    delete: owned,
                },
            });
        }
        Ok(AlbumSnapshot {
            provider: Provider::Immich,
            scope: session.scope.clone(),
            albums,
            access: ScanAccess::Full,
            collections,
        })
    }
}

impl OriginalExport for ImmichBackend {
    fn export<'a>(
        &'a self,
        io: ReadIo<'a>,
        request: ExportRequest<'a>,
    ) -> Io<'a, TransferBundle, ShellFailure> {
        Box::pin(async move { self.export_originals(&io, request).await })
    }
}

impl OriginalImport for ImmichBackend {
    fn scope(&self) -> &str {
        &self.session.scope
    }

    fn supports_move(&self) -> bool {
        true
    }

    fn admit(&self, _window: &dyn ImportWindow, _keys: &[AssetKey]) -> Result<(), String> {
        Ok(())
    }

    fn import<'a>(
        &'a self,
        io: ReadIo<'a>,
        window: &'a mut dyn ImportWindow,
        request: ImportRequest<'a>,
    ) -> Io<'a, CreatedCopies> {
        Box::pin(async move { self.import_bundle(&io, window, request).await })
    }
}

impl SourceDeletion for ImmichBackend {
    fn delete<'a>(
        &'a self,
        io: ReadIo<'a>,
        stage: suwop_repository::stage::DurableStage,
        attempt: DeletionAttempt,
    ) -> BoxFuture<'a, DeletionOutcome> {
        Box::pin(async move { self.delete_sources(&io, stage, attempt).await })
    }
}

impl CatalogListing for ImmichBackend {
    fn list<'a>(
        &'a self,
        io: ReadIo<'a>,
        request: ListRequest,
    ) -> Io<'a, super::ListResult, ShellFailure> {
        Box::pin(async move {
            io.check(&[])?;
            Ok(super::ListResult::Immich(crate::immich::ListingPages::new(
                request.now,
            )))
        })
    }
}

impl FavoriteWrite for ImmichBackend {
    fn batch_size(&self) -> usize {
        1
    }

    fn saved_status(&self) -> &'static str {
        "Immich のお気に入りを保存しました。"
    }

    fn set_favorite<'a>(
        &'a self,
        io: ReadIo<'a>,
        keys: &'a [AssetKey],
        value: bool,
        _expected_apple: &'a [crate::apple_write::AppleFavoriteWitness],
    ) -> Io<'a, Vec<StoredAsset>> {
        Box::pin(async move {
            let mut records = Vec::new();
            for key in keys {
                let asset = self
                    .session
                    .favorite(io.ctx(), &key.asset_id, value)
                    .await?;
                records.push(self.record(&io, &asset).await?);
            }
            Ok::<_, String>(records)
        })
    }
}

impl MetadataWrite for ImmichBackend {
    fn change_metadata<'a>(
        &'a self,
        io: ReadIo<'a>,
        keys: &'a [AssetKey],
        change: &'a MetadataChange,
    ) -> Io<'a, Vec<StoredAsset>> {
        Box::pin(async move {
            let ids: Vec<_> = keys.iter().map(|k| k.asset_id.clone()).collect();
            let assets = self.session.metadata(io.ctx(), &ids, change).await?;
            let mut records = Vec::new();
            for asset in assets {
                records.push(self.record(&io, &asset).await?);
            }
            Ok::<_, String>(records)
        })
    }
}

impl AlbumReader for ImmichBackend {
    fn album_scope(&self) -> &str {
        &self.session.scope
    }

    fn read_albums<'a>(&'a self, io: ReadIo<'a>) -> Io<'a, AlbumSnapshot> {
        Box::pin(async move { self.read_owned_albums(&io).await })
    }
}

impl AlbumCreator for ImmichBackend {
    fn create_album<'a>(&'a self, io: ReadIo<'a>, title: &'a str) -> Io<'a, StoredAlbum> {
        Box::pin(async move {
            let album = self.session.create_album(io.ctx(), title).await?;
            Ok::<_, String>(StoredAlbum {
                key: AlbumKey {
                    provider: Provider::Immich,
                    scope: self.session.scope.clone(),
                    album_id: album.id,
                },
                title: album.album_name,
                members: Vec::new(),
                permissions: AlbumPermissions::default(),
            })
        })
    }
}

impl AlbumEditor for ImmichBackend {
    fn edit_collection<'a>(
        &'a self,
        io: ReadIo<'a>,
        edit: &'a crate::albums::CollectionEdit,
        _expected: &'a AlbumSnapshot,
    ) -> Io<'a, ()> {
        Box::pin(async move {
            if edit.action != crate::albums::CollectionAction::SetDateOrder {
                return Err("Immich の任意順・フォルダー操作は未対応です。Apple Photos を利用してください。".into());
            }
            let key = edit.key.as_ref().ok_or("アルバムがありません。")?;
            self.session
                .set_album_date_order(
                    io.ctx(),
                    &key.album_id,
                    edit.order.ok_or("日時順がありません。")?,
                )
                .await
        })
    }
    fn edit_album<'a>(
        &'a self,
        io: ReadIo<'a>,
        key: &'a AlbumKey,
        edit: &'a AlbumEdit,
    ) -> Io<'a, ()> {
        Box::pin(async move {
            let ctx = io.ctx();
            match edit.action {
                AlbumAction::Rename => {
                    self.session
                        .rename_album(
                            ctx,
                            &key.album_id,
                            edit.title.as_deref().ok_or("名前がありません。")?,
                        )
                        .await
                }
                AlbumAction::Delete => self.session.delete_album(ctx, &key.album_id).await,
                AlbumAction::Add | AlbumAction::Remove => {
                    let ids = edit
                        .keys
                        .iter()
                        .map(|k| k.asset_id.clone())
                        .collect::<Vec<_>>();
                    self.session
                        .change_album_members(
                            ctx,
                            &key.album_id,
                            &ids,
                            matches!(edit.action, AlbumAction::Add),
                        )
                        .await
                }
            }
        })
    }
}
