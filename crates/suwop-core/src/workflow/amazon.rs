use super::{JournalChange, Runtime};
use crate::{
    amazon::{Connection, UploadRecord, UploadRecordPhase},
    app::{Event, ShellOperation, io},
    domain::{AssetKey, Provider},
    provider::{AmazonBackend, CatalogListing, ListRequest, ListResult},
    transport::OrdinarySessionGuard,
};
use serde_json::Value;
use std::collections::BTreeSet;

impl Runtime<'_> {
    pub(super) fn execute_provider_event(
        &mut self,
        event: Event,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + '_>>
    {
        match event {
            Event::ConfigureAmazon { credential_id, now } => {
                Box::pin(async move { self.configure_amazon(&credential_id, now).await })
            }
            Event::AddAmazonConnection { credential_id, now } => {
                Box::pin(async move { self.add_amazon_connection(&credential_id, now).await })
            }
            Event::ActivateAmazonConnection { scope } => {
                Box::pin(async move { self.activate_amazon_connection(&scope) })
            }
            Event::DisconnectAmazonConnection { scope } => {
                Box::pin(async move { self.disconnect_amazon_connection(&scope).await })
            }
            Event::ReconnectAmazonConnection {
                scope,
                credential_id,
                now,
            } => Box::pin(async move {
                self.reconnect_amazon_connection(&scope, &credential_id, now)
                    .await
            }),
            Event::DisconnectAmazon => Box::pin(async move { self.disconnect_amazon().await }),
            Event::ResolveAmazonUploads { id } => {
                Box::pin(async move { self.resolve_amazon_uploads(&id).await })
            }
            Event::CopyTo {
                keys,
                destination,
                intent,
                id,
                now,
            } => Box::pin(async move {
                self.copy_to(&keys, destination, intent, &id, now).await?;
                Ok("コピーを検証しました。元データは残っています。".into())
            }),
            _ => Box::pin(async { Err("不正な操作です。".into()) }),
        }
    }

    /// The active field is an alias of one roster entry; routing by scope
    /// never uses it as authority for a different account.
    pub(super) fn amazon_connection_for_scope(&self, scope: &str) -> Result<&Connection, String> {
        let mut matching = self
            .roster
            .amazon_connections
            .iter()
            .filter(|c| c.scope == scope);
        let saved = matching.next();
        if matching.next().is_some() {
            return Err(
                "Amazon Photosの接続先が重複しています。接続設定を確認してください。".into(),
            );
        }
        saved.ok_or_else(|| "このAmazon Photosアカウントへ再接続してください。".into())
    }

    fn amazon_scopes(&self) -> BTreeSet<String> {
        self.roster
            .amazon_connections
            .iter()
            .map(|c| c.scope.clone())
            .collect()
    }

    pub(super) fn amazon_backend_for_scope(&self, scope: &str) -> Result<AmazonBackend, String> {
        Ok(AmazonBackend::new(
            self.amazon_connection_for_scope(scope)?.clone(),
            self.ordinary_revision.clone(),
            OrdinarySessionGuard {
                generation: self.ordinary_generation.clone(),
                expected: self.started_ordinary_generation,
            },
        ))
    }

    pub(super) fn amazon_session(
        &self,
        keys: &[AssetKey],
        purpose: crate::transport::OrdinaryContentPurpose,
    ) -> Result<Connection, String> {
        let first = keys.first().ok_or("写真が選択されていません。")?;
        if keys
            .iter()
            .any(|k| k.provider != Provider::Amazon || k.scope != first.scope)
        {
            return Err("Amazon Photosのアカウントが一致しません。".into());
        }
        Ok(self
            .amazon_backend_for_scope(&first.scope)?
            .session(keys, purpose))
    }

    pub(super) async fn configure_amazon(
        &mut self,
        credential_id: &str,
        now: f64,
    ) -> Result<String, String> {
        self.adopt_amazon_connection(credential_id, now, None, true)
            .await
    }

    pub(super) async fn add_amazon_connection(
        &mut self,
        credential_id: &str,
        now: f64,
    ) -> Result<String, String> {
        self.adopt_amazon_connection(credential_id, now, None, false)
            .await
    }

    pub(super) async fn reconnect_amazon_connection(
        &mut self,
        scope: &str,
        credential_id: &str,
        now: f64,
    ) -> Result<String, String> {
        if let Err(error) = self.amazon_connection_for_scope(scope) {
            self.discard_provisional_amazon_credential(credential_id)
                .await;
            return Err(error);
        }
        self.adopt_amazon_connection(credential_id, now, Some(scope), false)
            .await
    }

    async fn adopt_amazon_connection(
        &mut self,
        credential_id: &str,
        now: f64,
        expected_scope: Option<&str>,
        replace_active: bool,
    ) -> Result<String, String> {
        let mut connection = Connection::provisional(credential_id)?;
        if let Err(error) = connection.connect(self.ctx).await {
            self.discard_provisional_amazon_credential(credential_id)
                .await;
            return Err(error);
        }
        if self
            .roster
            .amazon_connections
            .iter()
            .any(|saved| saved.credential_id == credential_id && saved.scope != connection.scope)
        {
            return Err("Amazon Photosの保存済み認証の所有者が変わりました。別のログインで接続してください。".into());
        }
        if expected_scope.is_some_and(|scope| scope != connection.scope) {
            self.discard_provisional_amazon_credential(credential_id)
                .await;
            return Err("再接続するAmazon Photosのアカウントが違います。元のアカウントでログインしてください。".into());
        }
        let old = self.roster.clone();
        let scope = connection.scope.clone();
        let active = self
            .roster
            .amazon_connection
            .as_ref()
            .map(|c| c.scope.clone());
        let previous_accounts = self.roster.amazon_connections.clone();
        if replace_active && let Some(previous) = &active {
            self.forget_amazon_connection(previous);
        }
        self.roster.amazon_connections.retain(|c| c.scope != scope);
        self.roster.amazon_connections.push(connection.clone());
        if replace_active || active.as_ref().is_none_or(|previous| previous == &scope) {
            self.roster.amazon_connection = Some(connection);
        }
        self.invalidate_amazon_scope(&scope);
        if let Err(error) = self.save_accounts(Some(crate::domain::Provider::Amazon)) {
            self.roster = old;
            // A failed response can follow a committed save. Preserve both
            // credentials so a restart can use whichever settings are durable.
            return Err(error);
        }
        for previous in previous_accounts {
            self.discard_provisional_amazon_credential(&previous.credential_id)
                .await;
        }
        let warning = self.refresh_amazon_scope(&scope, now).await;
        if warning.is_err() {
            self.invalidate_amazon_scope(&scope);
        }
        if let Some(warning) = warning? {
            return Err(warning);
        }
        Ok("Amazon Photosに接続しました。".into())
    }

    pub(super) fn activate_amazon_connection(&mut self, scope: &str) -> Result<String, String> {
        let connection = self.amazon_connection_for_scope(scope)?.clone();
        self.roster.amazon_connection = Some(connection);
        self.save_roster()?;
        Ok("Amazon Photosの操作先を切り替えました。".into())
    }

    fn forget_amazon_connection(&mut self, scope: &str) {
        self.roster.amazon_connections.retain(|c| c.scope != scope);
        self.roster
            .connection_names
            .retain(|entry| entry.key.provider != Provider::Amazon || entry.key.scope != scope);
    }

    /// A connected account without a current inventory is Unavailable, never
    /// absent: absence would let Apple/Immich-only claims ignore Amazon.
    pub(super) fn invalidate_amazon(&mut self) {
        for scope in self.amazon_scopes() {
            self.invalidate_amazon_scope(&scope);
        }
    }

    fn invalidate_amazon_scope(&mut self, scope: &str) {
        self.access.invalidate_scope(Provider::Amazon, scope);
    }

    /// Remove a login reference that was never durably adopted. A credential
    /// still referenced by any account is never removed.
    async fn discard_provisional_amazon_credential(&self, credential_id: &str) {
        if self
            .roster
            .amazon_connections
            .iter()
            .chain(self.roster.amazon_connection.iter())
            .any(|c| c.credential_id == credential_id)
        {
            return;
        }
        let _: Result<Value, _> = io(
            self.ctx,
            ShellOperation::RemoveAmazonCredential {
                account: credential_id.into(),
            },
        )
        .await;
    }

    pub(super) async fn disconnect_amazon(&mut self) -> Result<String, String> {
        let scope = self
            .roster
            .amazon_connection
            .as_ref()
            .ok_or("Amazon Photosに接続してください。")?
            .scope
            .clone();
        self.disconnect_amazon_connection(&scope).await
    }

    pub(super) async fn disconnect_amazon_connection(
        &mut self,
        scope: &str,
    ) -> Result<String, String> {
        let connection = self.amazon_connection_for_scope(scope)?.clone();
        let old = self.roster.clone();
        self.forget_amazon_connection(scope);
        if self
            .roster
            .amazon_connection
            .as_ref()
            .is_some_and(|c| c.scope == scope)
        {
            self.roster.amazon_connection = None;
        }
        if let Err(error) = self.save_accounts(Some(crate::domain::Provider::Amazon)) {
            self.roster = old;
            return Err(error);
        }
        self.discard_provisional_amazon_credential(&connection.credential_id)
            .await;
        Ok("Amazon Photosの接続を解除しました。転送履歴は保持しています。".into())
    }

    /// Each account fails independently; a failure never erases another inventory.
    /// `Ok(Some(_))` reports Limited partial catalogs at the unofficial page cap.
    pub(super) async fn refresh_amazon(&mut self, now: f64) -> Result<Option<String>, String> {
        let mut warnings = Vec::new();
        for scope in self.amazon_scopes() {
            match self.refresh_amazon_scope(&scope, now).await {
                Ok(Some(warning)) => warnings.push(warning),
                Ok(None) => {}
                Err(error) => {
                    self.invalidate_amazon_scope(&scope);
                    warnings.push(error);
                }
            }
        }
        self.read_io().check_ordinary()?;
        Ok((!warnings.is_empty()).then(|| warnings.join("\n")))
    }

    async fn refresh_amazon_scope(
        &mut self,
        scope: &str,
        now: f64,
    ) -> Result<Option<String>, String> {
        let backend = self.amazon_backend_for_scope(scope)?;
        let listing = backend
            .list(
                self.read_io(),
                ListRequest {
                    permission: false,
                    preview_limit: None,
                    now,
                },
            )
            .await?;
        let ListResult::Amazon(mut pages) = listing else {
            return Err("Amazon Photosの一覧を完了できませんでした。".into());
        };
        let scan = self.begin_remote(Provider::Amazon, scope)?;
        let result = async {
            while let Some(mut records) = pages.next(&backend, &self.read_io()).await? {
                self.preserve_original_fingerprints(&mut records);
                self.check_content_generation(&[])?;
                let unique = self
                    .catalog
                    .write(|tx| {
                        let mut ids = BTreeSet::new();
                        for r in &records {
                            if !ids.insert(&r.key.asset_id)
                                || tx.scan_seen(scan, &r.key.asset_id)?
                            {
                                return Ok(false);
                            }
                        }
                        tx.scan_batch(scan, &records, &[])?;
                        Ok(true)
                    })
                    .map_err(|_| crate::session::STORAGE_ERROR)?
                    .value;
                if !unique {
                    return Err("Amazon Photosのページが重複しました。一覧は未完了です。".into());
                }
            }
            let warning = pages.warning();
            let access = if warning.is_some() {
                super::ScanAccess::Limited
            } else {
                super::ScanAccess::Full
            };
            self.finish_remote(scan, Provider::Amazon, scope, access, now)?;
            Ok(warning)
        }
        .await;
        if result.is_err() {
            self.catalog
                .write(|tx| tx.cancel_scan(scan))
                .map_err(|_| crate::session::STORAGE_ERROR)?;
        }
        result
    }

    /// Find the one node a lost POST may have created, by reads only.
    async fn find_uploaded_node(&self, saved: &UploadRecord) -> Result<String, String> {
        let connection = self
            .amazon_backend_for_scope(&saved.scope)?
            .listing_session();
        // A lost POST response must only trigger reads. Require one
        // candidate, then verify its actual bytes before clearing the fence.
        let mut offset = 0;
        let mut candidates = Vec::new();
        let mut expected = None;
        let mut seen = BTreeSet::new();
        loop {
            if offset >= 9999 {
                return Err("保存結果の探索がAmazon Photosの一覧上限に達しました。再送せずAmazon Photos上で確認してください。".into());
            }
            let (total, nodes) = connection.page(self.ctx, offset).await?;
            if expected.is_some_and(|old| old != total) || (nodes.is_empty() && offset != total) {
                return Err(
                    "保存結果の探索中に一覧が変わりました。書込みは再送していません。".into(),
                );
            }
            expected = Some(total);
            for node in nodes {
                if !seen.insert(node.id.clone()) {
                    return Err("保存結果の探索でページが重複しました。".into());
                }
                offset += 1;
                if node.content_properties.size == saved.signature.bytes
                    && node.content_properties.md5.eq_ignore_ascii_case(&saved.md5)
                {
                    candidates.push(node.id);
                }
            }
            if offset >= total {
                break;
            }
        }
        if candidates.len() != 1 {
            return Err("保存結果の写真を一意に特定できません。書込みは再送しません。Amazon Photos上で確認してください。".into());
        }
        Ok(candidates.remove(0))
    }

    /// Journal reconciliation reads only the Amazon destination, never the
    /// original source, which may since have been deleted or hidden. It never
    /// changes a receipt phase or grants Move/deletion authority.
    pub(super) async fn resolve_amazon_uploads(&mut self, id: &str) -> Result<String, String> {
        let scope = self
            .roster
            .amazon_connection
            .as_ref()
            .ok_or("Amazon Photosに接続してください。")?
            .scope
            .clone();
        self.workspace(id).await?;
        let mut after = None;
        let mut index = 0;
        loop {
            let page = self
                .catalog
                .read(|tx| tx.journal_page::<UploadRecord>(after, 128))
                .map_err(|_| crate::journal_store::ERROR)?;
            if page.is_empty() {
                break;
            }
            for (ordinal, row) in page {
                after = Some(ordinal);
                let saved = row.value;
                if saved.scope != scope || saved.phase() == UploadRecordPhase::Verified {
                    continue;
                }
                self.revisions = crate::journal_store::Revisions::default();
                self.revisions.record(&saved, row.rev);
                self.records.amazon_uploads = vec![saved.clone()];
                let node_id = if let Some(node_id) = &saved.node_id {
                    node_id.clone()
                } else {
                    let node_id = self.find_uploaded_node(&saved).await?;
                    self.persist_stage(JournalChange::AmazonCreated {
                        record: saved.clone(),
                        node_id: node_id.clone(),
                    })?;
                    node_id
                };
                let created = UploadRecord {
                    node_id: Some(node_id.clone()),
                    ..saved
                };
                // Bind the exact journaled destination. Current owner, generation,
                // protection and denial still apply to it; drift keeps the fence.
                let key = AssetKey {
                    provider: Provider::Amazon,
                    scope: scope.clone(),
                    asset_id: node_id,
                };
                let keys = std::slice::from_ref(&key);
                self.check_keys(keys)?;
                let connection = self.amazon_session(
                    keys,
                    crate::transport::OrdinaryContentPurpose::DestinationReadback,
                )?;
                let node = connection.node(self.ctx, &key.asset_id).await?;
                let path = format!("{}/amazon-{index}", self.directory("reconcile")?);
                let hash = connection.download(self.ctx, &node, &path).await?;
                if hash.signature != created.signature || hash.md5 != created.md5 {
                    return Err(
                        "Amazon Photosの原本と転送記録が一致しません。元の原本は残します。".into(),
                    );
                }
                self.check_keys(keys)?;
                self.persist_stage(JournalChange::AmazonVerified(created))?;
                index += 1;
            }
        }
        Ok(
            "Amazon Photosのアップロード結果を再取得して照合しました。書込みの再送はしていません。"
                .into(),
        )
    }
}
