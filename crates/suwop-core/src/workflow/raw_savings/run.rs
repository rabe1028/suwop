use super::{
    AssetKey, FileSignature, Inspection, Provider, ResourceRole, Runtime, STACK, STALE,
    ShellOperation, StoreError, Target, TransferBundle, file, io, require, verify_apple,
    verify_stack,
};

impl Runtime<'_> {
    fn raw_remote_keys(
        &self,
        old: &TransferBundle,
        target: &Target,
    ) -> Result<Vec<AssetKey>, String> {
        self.catalog
            .read(|tx| {
                old.files
                    .iter()
                    .map(|item| {
                        let hash = item.resource.sha1.as_deref().ok_or(StoreError::Invalid)?;
                        let matches = tx.original_matches(Provider::Immich, &target.scope, hash)?;
                        let [asset] = matches.as_slice() else {
                            return Err(StoreError::Stale);
                        };
                        if !tx.can_operate(&asset.key, true)?
                            || tx.visible_id(&asset.key, true)?.is_none()
                        {
                            return Err(StoreError::Stale);
                        }
                        Ok(asset.key.clone())
                    })
                    .collect()
            })
            .map_err(|_| STACK.into())
    }

    async fn raw_export(&self, keys: &[AssetKey], name: &str) -> Result<TransferBundle, String> {
        self.check_catalog_source(keys)?;
        let bundle = self.export(keys, name).await?;
        self.check_transfer_trash(&bundle.assets, None)?;
        Ok(bundle)
    }

    async fn remote_proof(
        &self,
        keys: &[AssetKey],
        jpeg: &FileSignature,
        raw: &FileSignature,
    ) -> Result<(), String> {
        let bundle = self.raw_export(keys, "archive").await?;
        verify_stack(&bundle, jpeg, raw)?;
        // Reading the second original can take minutes. Recheck membership
        // and identity of both owned assets after the last byte arrives.
        let session = self.immich_session_for_scope(&keys[0].scope).await?;
        let readback = session.destination_readback(keys)?;
        for item in &bundle.assets {
            let current = readback.asset(self.ctx, &item.key.asset_id).await?;
            let fresh = current.record(&session.scope, None, None);
            require(
                fresh.key == item.key
                    && fresh.checksums() == item.checksums()
                    && fresh.name == item.name
                    && fresh.immich_visibility == item.immich_visibility
                    && fresh.immich_stack_membership == item.immich_stack_membership
                    && fresh.immich_stack == item.immich_stack
                    && !fresh.is_offline,
                STACK,
            )?;
        }
        Ok(())
    }

    async fn inspect_raw(&self, source: &AssetKey) -> Result<Inspection, String> {
        let facts: Inspection = io(
            self.ctx,
            ShellOperation::AppleRawInspect {
                source: source.clone(),
            },
        )
        .await?;
        require(facts.source.asset.key == *source, STALE)?;
        facts.validate()?;
        Ok(facts)
    }

    pub(in crate::workflow) async fn diagnose_apple_raw(
        &mut self,
        keys: &[AssetKey],
        target: &Target,
        id: &str,
    ) -> Result<String, String> {
        crate::apple_visibility::valid_operation_id(id)?;
        let [source] = keys else {
            return Err(STALE.into());
        };
        require(
            target.provider == Provider::Immich && source.provider == Provider::Apple,
            STALE,
        )?;
        self.check_copy_scope(target)?;
        self.check_catalog_source(keys)?;
        let before = self.inspect_raw(source).await?;
        self.workspace(id).await?;
        let original = self.raw_export(keys, "source").await?;
        verify_apple(&original, &before.source.asset)?;
        let remote = self.raw_remote_keys(&original, target)?;
        let jpeg = &file(&original, ResourceRole::Image)?.signature;
        let raw = &file(&original, ResourceRole::RawImage)?.signature;
        self.remote_proof(&remote, jpeg, raw).await?;
        self.inspect_raw(source).await?.follows(&before)?;
        self.check_copy_scope(target)?;
        self.check_content_generation(keys)?;
        self.check_catalog_source(&remote)?;
        require(self.raw_remote_keys(&original, target)? == remote, STACK)?;
        let destination = self
            .roster
            .immich_connections
            .iter()
            .find(|c| c.scope == target.scope)
            .ok_or(STALE)?;
        let (): () = io(
            self.ctx,
            ShellOperation::ShowRawDiagnosis {
                name: before.source.asset.name,
                raw_bytes: raw.bytes,
                jpeg_bytes: jpeg.bytes,
                albums: u64::try_from(before.albums.len()).map_err(|_| STALE)?,
                destination: destination.settings.address.clone(),
            },
        )
        .await?;
        Ok("RAW と JPEG の原本が一致しました。写真は変更していません。".into())
    }
}
