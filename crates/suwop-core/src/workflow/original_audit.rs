//! Read exactly the requested revision. Repair only an explicitly named pair
//! of existing owned originals. Neither operation creates transfer authority.
use super::{AssetKey, Provider, Runtime, ShellOperation, StoredAsset, TransferBundle};
use crate::{
    browser::GalleryDestinationKey as Target,
    domain::{ImmichStackState, ResourceRole, TransferFile},
    query::copy,
};
use suwop_repository::{StoreError, model::ImmichVisibility};

const STALE: &str = "対象の原本を確認できません。一覧を更新してください。";
const PAIR: &str = "同じ原本の未結合の組を確認できません。Immich のスタックを確認してください。";

fn original(bundle: &TransferBundle, role: ResourceRole) -> Result<&TransferFile, String> {
    let mut files = bundle.files.iter().filter(|f| f.resource.role == role);
    let file = files.next().ok_or(PAIR)?;
    if files.next().is_some()
        || file.resource.bytes != Some(file.signature.bytes)
        || !bundle
            .assets
            .iter()
            .flat_map(StoredAsset::originals)
            .any(|r| {
                r.role == role && r.sha1 == file.resource.sha1 && r.bytes == file.resource.bytes
            })
    {
        return Err(PAIR.into());
    }
    Ok(file)
}

/// `PhotoKit` sometimes types the alternate as `public.image` and gives
/// it the primary's filename. Preserve its catalog role. Only an exact
/// primary/alternate manifest can be compared with an owned JPEG/RAW pair.
fn source_file(bundle: &TransferBundle, role: ResourceRole) -> Result<&TransferFile, String> {
    if !bundle
        .files
        .iter()
        .all(|f| f.resource.role == ResourceRole::Image)
    {
        return original(bundle, role);
    }
    let suffix = match role {
        ResourceRole::Image => ":1",
        ResourceRole::RawImage => ":4",
        _ => return Err(PAIR.into()),
    };
    let file = bundle
        .files
        .iter()
        .find(|f| f.resource.id.ends_with(suffix))
        .ok_or(PAIR)?;
    if file.resource.bytes != Some(file.signature.bytes)
        || !bundle
            .assets
            .iter()
            .flat_map(StoredAsset::originals)
            .any(|r| r == &file.resource)
    {
        return Err(PAIR.into());
    }
    Ok(file)
}

fn unstacked(a: &StoredAsset, key: &AssetKey, role: ResourceRole, file: &TransferFile) -> bool {
    &a.key == key
        && a.immich_stack == ImmichStackState::Unstacked
        && a.immich_stack_membership.is_none()
        && a.immich_visibility == Some(ImmichVisibility::Timeline)
        && a.fingerprints_complete()
        && a.originals().count() == 1
        && a.originals().any(|r| {
            r.role == role && r.sha1 == file.resource.sha1 && r.bytes == file.resource.bytes
        })
}

fn same_source(before: &StoredAsset, fresh: &StoredAsset) -> bool {
    fresh.key == before.key
        && fresh.revision == before.revision
        && fresh.content_visible()
        && fresh.fingerprints_complete()
        && fresh.originals().count() == before.originals().count()
        && fresh.originals().zip(before.originals()).all(|(a, b)| {
            a.role == b.role
                && a.id == b.id
                && a.name == b.name
                && matches!(a.bytes, Some(1..))
                && b.sha1
                    .as_ref()
                    .is_none_or(|_| a.sha1 == b.sha1 && a.bytes == b.bytes)
        })
}

impl Runtime<'_> {
    fn audit_source(
        &self,
        keys: &[AssetKey],
        target: &Target,
        revision: &str,
    ) -> Result<StoredAsset, String> {
        let [key] = keys else {
            return Err(STALE.into());
        };
        if key.provider != Provider::Apple
            || key.scope != self.roster.apple_scope
            || revision.is_empty()
            || target.provider != Provider::Immich
        {
            return Err(STALE.into());
        }
        self.check_copy_scope(target)?;
        self.check_catalog_source(keys)?;
        self.catalog
            .read(|tx| {
                let a = tx.asset(key)?.ok_or(StoreError::Stale)?;
                if a.revision != revision || !copy::source_ok(tx, &a)? {
                    return Err(StoreError::Stale);
                }
                Ok(a)
            })
            .map_err(|_| STALE.into())
    }

    pub(super) async fn inspect_originals(
        &mut self,
        keys: &[AssetKey],
        target: &Target,
        id: &str,
        revision: &str,
    ) -> Result<String, String> {
        crate::apple_visibility::valid_operation_id(id)?;
        let before = self.audit_source(keys, target, revision)?;
        let reply: crate::app::auto_index::Fingerprints = crate::app::io_with_failure(
            self.ctx,
            ShellOperation::AppleFingerprint {
                keys: keys.to_vec(),
                network: true,
                expected: Some(revision.to_owned()),
            },
        )
        .await?;
        self.check_content_generation(keys)?;
        let [fresh] = reply.assets.as_slice() else {
            return Err(STALE.into());
        };
        if !same_source(&before, fresh) {
            return Err(STALE.into());
        }
        self.audit_source(keys, target, revision)?;
        if !before.fingerprints_complete() {
            self.catalog
                .write(|tx| {
                    if !tx.apply_apple_fingerprints(fresh)? {
                        return Err(StoreError::Stale);
                    }
                    Ok(())
                })
                .map_err(|_| STALE)?;
        }
        if fresh.originals().any(|r| r.role == ResourceRole::LiveVideo) {
            self.audit_live(fresh, target, id).await?;
        }
        Ok("原本を読み取りました。".into())
    }

    async fn audit_live(
        &mut self,
        apple: &StoredAsset,
        target: &Target,
        id: &str,
    ) -> Result<(), String> {
        let hash = apple
            .originals()
            .find(|r| r.role == ResourceRole::Image)
            .and_then(|r| r.sha1.as_deref())
            .ok_or(STALE)?;
        let found = self
            .catalog
            .read(|tx| tx.original_matches(Provider::Immich, &target.scope, hash))
            .map_err(|_| STALE)?;
        let remote = match found.as_slice() {
            [] => return Ok(()),
            [asset] => asset,
            _ => return Err("同じ静止画が複数あり、Live Photo の動画を特定できません。".into()),
        };
        if !remote
            .originals()
            .any(|r| r.role == ResourceRole::LiveVideo && r.sha1.is_none())
        {
            return Ok(());
        }
        let keys = std::slice::from_ref(&remote.key);
        self.check_catalog_source(keys)?;
        self.workspace(id).await?;
        let proof = self.export(keys, "live").await?;
        proof.validate()?;
        let [asset] = proof.assets.as_slice() else {
            return Err(STALE.into());
        };
        self.check_content_generation(std::slice::from_ref(&apple.key))?;
        self.check_catalog_source(keys)?;
        if asset.key != remote.key
            || asset.is_offline
            || asset.immich_visibility != remote.immich_visibility
            || !asset
                .originals()
                .any(|r| r.role == ResourceRole::Image && r.sha1.as_deref() == Some(hash))
        {
            return Err(STALE.into());
        }
        self.store_records(&proof.assets)?;
        if asset.originals().count() != apple.originals().count()
            || !apple.originals().all(|a| {
                asset
                    .originals()
                    .any(|r| r.role == a.role && r.sha1 == a.sha1 && r.bytes == a.bytes)
            })
        {
            return Err("Live Photo の原本が一致しません。動画の構成を確認してください。".into());
        }
        Ok(())
    }

    fn check_members(
        &self,
        source: &TransferBundle,
        target: &Target,
        pair: &[AssetKey; 2],
    ) -> Result<(), String> {
        if pair[0] == pair[1] || source.files.len() != 2 {
            return Err(PAIR.into());
        }
        self.check_catalog_source(pair)?;
        for (key, role) in pair
            .iter()
            .zip([ResourceRole::Image, ResourceRole::RawImage])
        {
            let file = source_file(source, role)?;
            let hash = file.resource.sha1.as_deref().ok_or(PAIR)?;
            self.catalog
                .read(|tx| {
                    let found = tx.original_matches(Provider::Immich, &target.scope, hash)?;
                    if !matches!(found.as_slice(),[a] if unstacked(a, key, role, file))
                        || !tx.can_operate(key, true)?
                        || tx.visible_id(key, true)?.is_none()
                        || !tx.fences(std::slice::from_ref(key))?.is_empty()
                    {
                        return Err(StoreError::Stale);
                    }
                    Ok(())
                })
                .map_err(|_| PAIR)?;
        }
        Ok(())
    }

    pub(super) async fn repair_raw_stack(
        &mut self,
        keys: &[AssetKey],
        target: &Target,
        id: &str,
        revision: &str,
        pair: &[AssetKey; 2],
    ) -> Result<String, String> {
        crate::apple_visibility::valid_operation_id(id)?;
        let before = self.audit_source(keys, target, revision)?;
        if !self.records.pending_uploads.is_empty() || !self.records.upload_intents.is_empty() {
            return Err(
                "中断したコピーを先に確認してください。スタックは変更していません。".into(),
            );
        }
        self.workspace(id).await?;
        let source = self.export(keys, "source").await?;
        source.validate()?;
        let [fresh] = source.assets.as_slice() else {
            return Err(STALE.into());
        };
        if !same_source(&before, fresh) {
            return Err(STALE.into());
        }
        self.check_members(&source, target, pair)?;
        let mut remote = self.export(pair, "pair").await?;
        remote.validate()?;
        if remote.files.len() != 2 || remote.assets.len() != 2 {
            return Err(PAIR.into());
        }
        for ((key, asset), role) in pair
            .iter()
            .zip(&remote.assets)
            .zip([ResourceRole::Image, ResourceRole::RawImage])
        {
            let file = source_file(&source, role)?;
            if !unstacked(asset, key, role, file)
                || file.signature != original(&remote, role)?.signature
            {
                return Err(PAIR.into());
            }
        }
        self.audit_source(keys, target, revision)?;
        self.check_members(&source, target, pair)?;
        self.check_transfer_trash(&remote.assets, None)?;
        self.check_content_generation(keys)?;
        self.store_records(&source.assets)?;
        let result = self
            .join_pairs(
                &source.assets,
                &target.scope,
                &mut remote.assets,
                vec![[0, 1]],
            )
            .await
            .and_then(|_| {
                if remote.assets[0]
                    .immich_stack_membership
                    .as_ref()
                    .is_none_or(|m| m.primary_asset_id != pair[0].asset_id)
                {
                    return Err(PAIR.into());
                }
                self.store_records(&remote.assets)
            });
        if result.is_err() {
            self.invalidate_key_accounts(pair);
        }
        result?;
        Ok("両方の原本とスタックを確認しました。".into())
    }
}
