use super::{CatalogAccess, Runtime};
use crate::{
    albums::{
        AlbumAction, AlbumEdit, AlbumKey, AlbumSnapshot, validate_edit, validate_snapshot,
        validate_title,
    },
    domain::{Provider, ScanAccess},
    provider::{Ability, PROVIDERS, offers, unsupported},
};

use crate::session::STORAGE_ERROR;
use suwop_catalog::StoreError;

impl Runtime<'_> {
    pub(super) async fn refresh_albums(&mut self) -> Result<String, String> {
        let mut errors = Vec::new();
        if let Err(error) = self.ensure_session().await {
            self.invalidate_albums(Provider::Immich);
            errors.push(error);
        }
        let registry = self.registry();
        for provider in PROVIDERS {
            if registry.album_reader(provider).is_none() {
                continue;
            }
            if let Err(error) = self.reload_albums(provider).await {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok("アルバムを更新しました。".into())
        } else {
            Err(errors.join("\n"))
        }
    }

    pub(super) async fn reload_albums(&mut self, provider: Provider) -> Result<(), String> {
        let result = self.read_albums(provider).await.and_then(|snapshot| {
            self.catalog
                .write(|tx| {
                    let scope = tx.scope(provider, &snapshot.scope)?;
                    tx.put_album_scope(scope, snapshot.access, &snapshot.collections)?;
                    for (ordinal, album) in snapshot.albums.iter().enumerate() {
                        let id = tx.put_album(
                            scope,
                            &album.key.album_id,
                            i64::try_from(ordinal).map_err(|_| StoreError::Invalid)?,
                            &album.title,
                            &album.permissions,
                        )?;
                        for (index, batch) in album.members.chunks(512).enumerate() {
                            let ids = batch.iter().map(|k| k.asset_id.clone()).collect::<Vec<_>>();
                            tx.put_members(
                                id,
                                i64::try_from(index * 512).map_err(|_| StoreError::Invalid)?,
                                &ids,
                            )?;
                        }
                    }
                    Ok(())
                })
                .map_err(|e| crate::journal_store::failure(&self.access, e))?;
            Ok(snapshot)
        });
        match result {
            Ok(snapshot) => {
                self.state
                    .albums
                    .retain(|s| s.provider != provider || s.scope != snapshot.scope);
                self.state.albums.push(snapshot);
                Ok(())
            }
            Err(error) => {
                self.invalidate_albums(provider);
                Err(error)
            }
        }
    }

    pub(super) fn invalidate_albums(&mut self, provider: Provider) {
        let scope = self.current_album_scope(provider).or_else(|| {
            (provider == Provider::Immich)
                .then(|| self.active_immich_scope().ok().flatten())
                .flatten()
        });
        if self
            .catalog
            .write(|tx| tx.invalidate_albums(provider, scope.as_deref()))
            .is_err()
        {
            self.access.mark_uncertain();
        }
        for s in self.state.albums.iter_mut().filter(|s| {
            s.provider == provider && scope.as_ref().is_none_or(|scope| &s.scope == scope)
        }) {
            s.access = ScanAccess::Unavailable;
        }
    }

    pub(super) fn current_album_scope(&self, provider: Provider) -> Option<String> {
        self.registry()
            .album_reader(provider)
            .map(|reader| reader.album_scope().to_owned())
    }

    async fn read_albums(&self, provider: Provider) -> Result<AlbumSnapshot, String> {
        let registry = self.registry();
        let albums = registry
            .album_reader(provider)
            .ok_or_else(|| registry.missing(provider, Ability::AlbumRead))?;
        let snapshot = albums.read_albums(self.read_io()).await?;
        validate_snapshot(&snapshot, provider, albums.album_scope())?;
        Ok(snapshot)
    }

    pub(super) async fn create_album(
        &mut self,
        provider: Provider,
        title: &str,
    ) -> Result<String, String> {
        validate_title(title)?;
        if !offers(provider, Ability::AlbumCreate) {
            return Err(unsupported(provider, Ability::AlbumCreate));
        }
        self.ensure_connections([provider]).await?;
        let registry = self.registry();
        let creator = registry
            .album_creator(provider)
            .ok_or_else(|| registry.missing(provider, Ability::AlbumCreate))?;
        let scope = registry
            .album_reader(provider)
            .ok_or_else(|| registry.missing(provider, Ability::AlbumRead))?
            .album_scope()
            .to_owned();
        let title = title.trim();
        let result = creator.create_album(self.read_io(), title).await;
        // A failed callback can still have committed. Never silently retry creation.
        self.invalidate_albums(provider);
        let created = result?;
        if created.key.provider != provider || created.key.scope != scope || created.title != title
        {
            return Err(
                "作成したアルバムの保存先または名前を確認できません。一覧を更新してください。"
                    .into(),
            );
        }
        self.reload_albums(provider).await?;
        if self
            .stored_album(&created.key, false, Some(&[]))?
            .is_none_or(|a| a.title != title)
        {
            self.invalidate_albums(provider);
            return Err("作成したアルバムを再取得できません。一覧を更新してください。".into());
        }
        Ok("アルバムを作成しました。".into())
    }

    pub(super) async fn edit_album(
        &mut self,
        key: &AlbumKey,
        edit: &AlbumEdit,
    ) -> Result<String, String> {
        if !offers(key.provider, Ability::AlbumEdit) {
            return Err(unsupported(key.provider, Ability::AlbumEdit));
        }
        self.ensure_connections([key.provider]).await?;
        if !edit.keys.is_empty() {
            self.check_keys(&edit.keys)?;
        }
        let registry = self.registry();
        let albums = registry
            .album_editor(key.provider)
            .ok_or_else(|| registry.missing(key.provider, Ability::AlbumEdit))?;
        let reader = registry
            .album_reader(key.provider)
            .ok_or_else(|| registry.missing(key.provider, Ability::AlbumRead))?;
        if key.scope != reader.album_scope() {
            return Err("アルバムの保存先が変わっています。".into());
        }
        // Capabilities and membership must be fresh before each mutation.
        self.reload_albums(key.provider).await?;
        let album = self
            .stored_album(key, true, Some(&edit.keys))?
            .ok_or("アルバムを確認できません。")?;
        validate_edit(&album, edit)?;
        let mut edit = edit.clone();
        edit.title = edit.title.map(|s| s.trim().into());
        if matches!(edit.action, AlbumAction::Add) {
            self.current_assets(&edit.keys, CatalogAccess::Readable)?;
        }
        let result = albums.edit_album(self.read_io(), key, &edit).await;
        self.invalidate_albums(key.provider);
        result?;
        self.reload_albums(key.provider).await?;
        self.verify_album_edit(key, &edit)?;
        Ok("アルバムを変更しました。写真の原本は残っています。".into())
    }

    pub(super) fn stored_album(
        &self,
        key: &AlbumKey,
        require_full: bool,
        selected: Option<&[crate::domain::AssetKey]>,
    ) -> Result<Option<crate::albums::StoredAlbum>, String> {
        self.catalog
            .read(|tx| {
                let Some(row) = tx
                    .albums_page(
                        true,
                        u64::MAX,
                        (0, 0),
                        1,
                        Some((key.provider, &key.scope, &key.album_id)),
                        None,
                    )?
                    .pop()
                else {
                    return Ok(None);
                };
                if require_full && !row.full {
                    return Ok(None);
                }
                let mut members = Vec::new();
                if let Some(keys) = selected {
                    for k in keys {
                        if tx.album_contains(row.id, &k.asset_id)? {
                            members.push(k.clone());
                        }
                    }
                } else {
                    loop {
                        let page = tx.members(
                            row.id,
                            i64::try_from(members.len()).map_err(|_| StoreError::Invalid)?,
                        )?;
                        let more = page.len() == 512;
                        members.extend(page.into_iter().map(|asset_id| crate::domain::AssetKey {
                            provider: key.provider,
                            scope: key.scope.clone(),
                            asset_id,
                        }));
                        if !more {
                            break;
                        }
                    }
                }
                Ok(Some(crate::albums::StoredAlbum {
                    key: key.clone(),
                    title: row.title,
                    members,
                    permissions: serde_json::from_str(&row.permissions)?,
                }))
            })
            .map_err(|_| STORAGE_ERROR.into())
    }
    fn verify_album_edit(&mut self, key: &AlbumKey, edit: &AlbumEdit) -> Result<(), String> {
        let owned = self.stored_album(key, false, Some(&edit.keys))?;
        let album = owned.as_ref();
        let verified = match edit.action {
            AlbumAction::Delete => album.is_none(),
            AlbumAction::Rename => album.is_some_and(|a| Some(&a.title) == edit.title.as_ref()),
            AlbumAction::Add | AlbumAction::Remove => album.is_some_and(|a| {
                edit.keys
                    .iter()
                    .all(|k| a.members.contains(k) == matches!(edit.action, AlbumAction::Add))
            }),
        };
        if verified {
            Ok(())
        } else {
            self.invalidate_albums(key.provider);
            Err("アルバムの保存結果を確認できません。一覧を更新してください。".into())
        }
    }
}
