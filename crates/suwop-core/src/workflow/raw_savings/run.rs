use super::{
    AssetKey, FileSignature, Inspection, Phase, Provider, Receipt, ResourceRole, RowRev, Runtime,
    STACK, STALE, ShellOperation, StoreError, Target, TransferBundle, TransferFile, TransferIntent,
    UNKNOWN, file, io, require, verify_apple, verify_stack,
};
use suwop_catalog::journal::Versioned;

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum ResultOfWrite<T> {
    Applied(T),
    Rejected {
        #[serde(rename = "notApplied")]
        message: String,
    },
}

fn key(source: &AssetKey) -> String {
    format!("raw.move.{}", source.id())
}
fn link(new: &AssetKey) -> String {
    format!("raw.link.{}", new.id())
}

pub(crate) fn held(
    tx: &suwop_catalog::ReadTx<'_>,
    selected: &AssetKey,
    target: &Target,
) -> Result<bool, StoreError> {
    if target.provider != Provider::Immich {
        return Ok(false);
    }
    let Some(old) = tx.kv::<AssetKey>(&link(selected))? else {
        return Ok(false);
    };
    Ok(tx.kv::<Receipt>(&key(&old.value))?.is_some_and(|r| {
        r.value.destination == *target && r.value.replacement.as_ref() == Some(selected)
    }))
}

/// A historical receipt is never a current equality claim. The viewer can
/// request another live read of the two originals using the same command.
pub(crate) fn notice(
    tx: &suwop_catalog::ReadTx<'_>,
    asset: Option<&crate::domain::StoredAsset>,
) -> Result<Option<String>, StoreError> {
    let Some(a) = asset.filter(|a| a.key.provider == Provider::Apple && a.content_visible()) else {
        return Ok(None);
    };
    let old = tx.kv::<AssetKey>(&link(&a.key))?;
    let k = old.as_ref().map_or(&a.key, |row| &row.value);
    let Some(row) = tx.kv::<Receipt>(&key(k))? else {
        return Ok(None);
    };
    let r = row.value;
    if r.source() != k || (old.is_some() && r.replacement.as_ref() != Some(&a.key)) {
        return Ok(None);
    }
    Ok(match r.phase {
        Phase::NotCreated => None,
        Phase::Creating | Phase::Deleting => Some(format!(
            "変更結果は未確認です。写真アプリで {} を確認してください。",
            r.jpeg_name
        )),
        Phase::Created => {
            let candidate = r.replacement.as_ref().ok_or(StoreError::Invalid)?;
            if tx.asset(candidate)?.is_some_and(|current| {
                !matches!(current.resources.as_slice(), [item] if item.role==ResourceRole::Image
                && item.name.eq_ignore_ascii_case(&r.jpeg_name))
            }) {
                Some(
                    "新しい写真が指定の JPEG 単体になっていません。元のペアを残しています。".into(),
                )
            } else {
                Some(format!(
                    "別端末で {} を確認してから再開してください。",
                    r.jpeg_name
                ))
            }
        }
        Phase::Archived => {
            Some("RAW 保管済み（移動時に Immich で照合済み）。メニューから再確認できます。".into())
        }
    })
}

impl Receipt {
    fn source(&self) -> &AssetKey {
        &self.original.source.asset.key
    }

    fn operation(
        &self,
        action: &str,
        expected: Option<Inspection>,
        jpeg: Option<TransferFile>,
    ) -> ShellOperation {
        ShellOperation::AppleRawReplacement {
            action: action.to_owned(),
            source: self.source().clone(),
            replacement: self.replacement.clone(),
            expected: expected.map(Box::new),
            file: jpeg.map(Box::new),
            jpeg_name: self.jpeg_name.clone(),
        }
    }

    fn verify_original(&self, bundle: &TransferBundle) -> Result<(), String> {
        verify_apple(bundle, &self.original.source.asset)?;
        require(
            file(bundle, ResourceRole::Image)?.signature == self.jpeg
                && file(bundle, ResourceRole::RawImage)?.signature == self.raw,
            STALE,
        )
    }
}

impl Runtime<'_> {
    fn raw_receipt(&self, selected: &AssetKey) -> Result<Option<Versioned<Receipt>>, String> {
        self.catalog
            .read(|tx| {
                if let Some(old) = tx.kv::<AssetKey>(&link(selected))? {
                    let row = tx
                        .kv::<Receipt>(&key(&old.value))?
                        .ok_or(StoreError::Stale)?;
                    if row.value.replacement.as_ref() != Some(selected)
                        || row.value.source() != &old.value
                    {
                        return Err(StoreError::Stale);
                    }
                    return Ok(Some(row));
                }
                let row = tx.kv::<Receipt>(&key(selected))?;
                if row.as_ref().is_some_and(|r| r.value.source() != selected) {
                    return Err(StoreError::Stale);
                }
                Ok(row)
            })
            .map_err(|_| STALE.into())
    }

    fn persist_raw(&self, receipt: &Receipt, rev: Option<RowRev>) -> Result<RowRev, String> {
        self.catalog
            .write(|tx| {
                if receipt.phase == Phase::Created {
                    let new = receipt.replacement.as_ref().ok_or(StoreError::Invalid)?;
                    if let Some(old) = tx.read().kv::<AssetKey>(&link(new))? {
                        if &old.value != receipt.source() {
                            return Err(StoreError::Stale);
                        }
                    } else {
                        tx.put_kv(&link(new), receipt.source(), None)?;
                    }
                }
                tx.put_kv(&key(receipt.source()), receipt, rev)
            })
            .map(|commit| commit.value)
            .map_err(|e| crate::journal_store::failure(&self.access, e))
    }

    async fn raw_prompt(&self, receipt: &Receipt, action: &str) -> Result<bool, String> {
        let dest = self
            .roster
            .immich_connections
            .iter()
            .find(|c| c.scope == receipt.destination.scope)
            .ok_or(STALE)?;
        io(
            self.ctx,
            ShellOperation::ConfirmRawSavings {
                action: action.to_owned(),
                name: receipt.original.source.asset.name.clone(),
                jpeg_name: receipt.jpeg_name.clone(),
                bytes: receipt.raw.bytes,
                destination: dest.settings.address.clone(),
            },
        )
        .await
    }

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

    async fn inspect_added(&self, receipt: &Receipt) -> Result<Inspection, String> {
        let fresh: Inspection = io(self.ctx, receipt.operation("inspect", None, None)).await?;
        let candidate = &fresh.replacement.as_ref().ok_or(STALE)?.asset;
        require(
            Some(&candidate.key) == receipt.replacement.as_ref()
                && matches!(candidate.resources.as_slice(), [r] if r.role == ResourceRole::Image && r.name.eq_ignore_ascii_case(&receipt.jpeg_name)),
            "追加した写真が指定した JPEG 単体になっていません。写真アプリで確認してください。元のペアは削除しません。",
        )?;
        fresh.follows(&receipt.original)?;
        Ok(fresh)
    }

    async fn prepare_raw(
        &self,
        source: &AssetKey,
        target: &Target,
        id: &str,
        previous: Option<RowRev>,
    ) -> Result<String, String> {
        let original: Inspection = io(
            self.ctx,
            ShellOperation::AppleRawReplacement {
                source: source.clone(),
                replacement: None,
                action: "inspect".into(),
                expected: None,
                file: None,
                jpeg_name: String::new(),
            },
        )
        .await?;
        original.validate()?;
        require(
            original.source.asset.key == *source && original.replacement.is_none(),
            STALE,
        )?;
        let keys = std::slice::from_ref(source);
        let old = self.raw_export(keys, "source").await?;
        verify_apple(&old, &original.source.asset)?;
        let remote = self.raw_remote_keys(&old, target)?;
        let jpeg = file(&old, ResourceRole::Image)?;
        let raw = file(&old, ResourceRole::RawImage)?;
        self.remote_proof(&remote, &jpeg.signature, &raw.signature)
            .await?;
        let mut receipt = Receipt {
            intent: TransferIntent::Move,
            phase: Phase::Creating,
            original,
            destination: target.clone(),
            replacement: None,
            jpeg_name: format!("Suwop-{id}.jpg"),
            remote,
            jpeg: jpeg.signature.clone(),
            raw: raw.signature.clone(),
        };
        if !self.raw_prompt(&receipt, "prepare").await? {
            return Ok("JPEG の作成をキャンセルしました。".into());
        }
        self.check_copy_scope(target)?;
        self.check_content_generation(keys)?;
        let rev = self.persist_raw(&receipt, previous)?;
        let result: ResultOfWrite<AssetKey> = io(
            self.ctx,
            receipt.operation("create", Some(receipt.original.clone()), Some(jpeg.clone())),
        )
        .await?;
        let new = match result {
            ResultOfWrite::Applied(key) => key,
            ResultOfWrite::Rejected { message } => {
                receipt.phase = Phase::NotCreated;
                self.persist_raw(&receipt, Some(rev))?;
                return Err(message);
            }
        };
        require(
            new.provider == Provider::Apple
                && new.scope == source.scope
                && new != *source
                && !new.asset_id.is_empty(),
            UNKNOWN,
        )?;
        receipt.replacement = Some(new);
        receipt.phase = Phase::Created;
        self.persist_raw(&receipt, Some(rev))?;
        self.inspect_added(&receipt).await?;
        self.raw_prompt(&receipt, "created").await?;
        Ok("JPEG を追加しました。別端末で確認するまで元のペアは残ります。".into())
    }

    async fn finish_raw(&self, mut receipt: Receipt, rev: RowRev) -> Result<String, String> {
        require(
            receipt.intent == TransferIntent::Move
                && matches!(receipt.phase, Phase::Created | Phase::Archived),
            UNKNOWN,
        )?;
        let new = receipt.replacement.as_ref().ok_or(STALE)?;
        let source = receipt.source();
        require(
            new.provider == Provider::Apple
                && new.scope == source.scope
                && new != source
                && source.scope == self.roster.apple_scope
                && receipt.remote.len() == 2
                && receipt.remote.iter().all(|key| {
                    key.provider == Provider::Immich && key.scope == receipt.destination.scope
                }),
            STALE,
        )?;
        let archived = receipt.phase == Phase::Archived;
        if !archived {
            self.check_catalog_source(std::slice::from_ref(source))?;
            self.check_catalog_source(std::slice::from_ref(new))?;
            self.inspect_added(&receipt).await?;
            if !self.raw_prompt(&receipt, "confirm").await? {
                return Ok("元のペアを残しました。".into());
            }
        }
        let replacement = self
            .raw_export(std::slice::from_ref(new), "replacement")
            .await?;
        require(
            replacement.files.len() == 1
                && file(&replacement, ResourceRole::Image)?.signature == receipt.jpeg,
            STALE,
        )?;
        if archived {
            self.remote_proof(&receipt.remote, &receipt.jpeg, &receipt.raw)
                .await?;
            self.raw_prompt(&receipt, "archived").await?;
            return Ok("RAW 保管済み".into());
        }
        let old = self
            .raw_export(std::slice::from_ref(source), "source")
            .await?;
        receipt.verify_original(&old)?;
        let remote = self.raw_remote_keys(&old, &receipt.destination)?;
        require(remote == receipt.remote, STACK)?;
        self.remote_proof(&remote, &receipt.jpeg, &receipt.raw)
            .await?;
        let fresh = self.inspect_added(&receipt).await?;
        let candidate = &fresh.replacement.as_ref().ok_or(STALE)?.asset;
        verify_apple(&replacement, candidate)?;
        self.check_copy_scope(&receipt.destination)?;
        self.check_content_generation(&[source.clone(), new.clone()])?;
        receipt.phase = Phase::Deleting;
        let rev = self.persist_raw(&receipt, Some(rev))?;
        let result: ResultOfWrite<bool> =
            io(self.ctx, receipt.operation("delete", Some(fresh), None)).await?;
        match result {
            ResultOfWrite::Applied(applied) => require(applied, UNKNOWN)?,
            ResultOfWrite::Rejected { message } => {
                receipt.phase = Phase::Created;
                self.persist_raw(&receipt, Some(rev))?;
                return Err(message);
            }
        }
        receipt.phase = Phase::Archived;
        self.persist_raw(&receipt, Some(rev))?;
        Ok("RAW 保管済み。Apple Photos には新しい JPEG を残しました。".into())
    }

    pub(in crate::workflow) async fn save_apple_raw(
        &mut self,
        keys: &[AssetKey],
        target: &Target,
        id: &str,
        intent: TransferIntent,
    ) -> Result<String, String> {
        crate::apple_visibility::valid_operation_id(id)?;
        let [source] = keys else {
            return Err(STALE.into());
        };
        require(
            intent == TransferIntent::Move
                && target.provider == Provider::Immich
                && source.provider == Provider::Apple,
            STALE,
        )?;
        self.check_copy_scope(target)?;
        self.check_catalog_source(keys)?;
        let row = self.raw_receipt(source)?;
        self.workspace(id).await?;
        if let Some(row) = row {
            if row.value.phase == Phase::NotCreated && row.value.source() == source {
                return self.prepare_raw(source, target, id, Some(row.rev)).await;
            }
            require(row.value.destination == *target, STALE)?;
            self.finish_raw(row.value, row.rev).await
        } else {
            self.prepare_raw(source, target, id, None).await
        }
    }
}
