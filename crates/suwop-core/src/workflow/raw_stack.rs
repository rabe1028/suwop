//! Pair only the two verified originals of one source. Never infer a
//! relationship from matching filenames, upload order or adjacent assets.
use super::{Provider, Runtime, StoredAsset, TransferBundle, TransferReceipt};
use crate::domain::{ImmichStackState, PhotoResource, ResourceRole};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const CONFLICT: &str =
    "RAW＋JPEG のスタック構成を確認できません。既存の組を変更せず、元の写真を残します。";

fn member(assets: &[StoredAsset], resource: &PhotoResource) -> Result<usize, String> {
    let mut candidates = assets.iter().enumerate().filter(|(_, a)| {
        a.originals().count() == 1
            && a.originals()
                .any(|r| r.role == resource.role && r.sha1.is_some() && r.sha1 == resource.sha1)
    });
    let (index, _) = candidates.next().ok_or(CONFLICT)?;
    if candidates.next().is_some() {
        return Err(CONFLICT.into());
    }
    Ok(index)
}

fn unchanged_original(old: &StoredAsset, new: &StoredAsset) -> bool {
    old.key == new.key
        && old.checksums() == new.checksums()
        && old.name == new.name
        && old.is_favorite == new.is_favorite
        && old.captured_at == new.captured_at
        && old.modified_at == new.modified_at
        && old.latitude == new.latitude
        && old.longitude == new.longitude
        && old.immich_visibility == new.immich_visibility
        && !new.is_offline
        && new.inventory_complete
}

pub(super) fn paired(a: &StoredAsset, b: &StoredAsset) -> bool {
    a.key != b.key
        && a.immich_stack_membership.as_ref().is_some_and(|m| {
            m.asset_count == 2
                && (m.primary_asset_id == a.key.asset_id || m.primary_asset_id == b.key.asset_id)
                && Some(m) == b.immich_stack_membership.as_ref()
        })
}

fn plan(receipt: &TransferReceipt, assets: &[StoredAsset]) -> Result<Vec<[usize; 2]>, String> {
    let mut result = Vec::new();
    let mut used = BTreeSet::new();
    if receipt.destination_provider != Provider::Immich {
        return Ok(result);
    }
    for source in &receipt.source {
        if source.key.provider != Provider::Apple || source.originals().count() != 2 {
            continue;
        }
        let (Some(image), Some(raw)) = (
            source.originals().find(|r| r.role == ResourceRole::Image),
            source
                .originals()
                .find(|r| r.role == ResourceRole::RawImage),
        ) else {
            continue;
        };
        let pair = [member(assets, image)?, member(assets, raw)?];
        if result.contains(&pair) {
            continue;
        }
        if !pair.iter().all(|&i| used.insert(i)) {
            return Err(CONFLICT.into());
        }
        let [a, b] = pair;
        if !paired(&assets[a], &assets[b])
            && pair
                .iter()
                .any(|&i| assets[i].immich_stack != ImmichStackState::Unstacked)
        {
            return Err(CONFLICT.into());
        }
        result.push(pair);
    }
    Ok(result)
}

pub(super) fn verify_move_pairs(
    receipt: &TransferReceipt,
    target: &TransferBundle,
) -> Result<(), String> {
    for [a, b] in plan(receipt, &target.assets)? {
        if !paired(&target.assets[a], &target.assets[b]) {
            return Err(CONFLICT.into());
        }
    }
    Ok(())
}

impl Runtime<'_> {
    /// Called only after `verify_copy` has checked the downloaded SHA-256 set.
    /// A lost POST reply leaves Copying. The next explicit attempt observes
    /// membership before deciding whether there is anything left to create.
    pub(super) async fn stack_verified_pair(
        &self,
        receipt: &TransferReceipt,
        bundle: &mut TransferBundle,
    ) -> Result<bool, String> {
        let assets = &mut bundle.assets;
        let pairs = plan(receipt, assets)?;
        if pairs.is_empty() {
            return Ok(false);
        }
        self.join_pairs(&receipt.source, &receipt.destination_scope, assets, pairs)
            .await
    }

    pub(super) async fn join_pairs(
        &self,
        originals: &[StoredAsset],
        scope: &str,
        assets: &mut [StoredAsset],
        pairs: Vec<[usize; 2]>,
    ) -> Result<bool, String> {
        let session = self.immich_session_for_scope(scope).await?;
        let source: Vec<_> = originals.iter().map(|a| a.key.clone()).collect();
        for [jpeg, raw] in pairs {
            if paired(&assets[jpeg], &assets[raw]) {
                continue;
            }
            let keys = [assets[jpeg].key.clone(), assets[raw].key.clone()];
            let readback = session.destination_readback(&keys)?;
            // The first download can predate a long RAW transfer. Recheck
            // both before POST: Immich can merge an existing primary's stack.
            for i in [jpeg, raw] {
                let old = &assets[i];
                let current = readback.asset(self.ctx, &old.key.asset_id).await?;
                let record = current.record(&session.scope, None, None);
                if record.immich_stack != ImmichStackState::Unstacked
                    || !unchanged_original(old, &record)
                {
                    return Err(CONFLICT.into());
                }
            }
            self.check_key_fences(&keys)?;
            self.check_content_generation(&source)?;
            self.check_transfer_trash(originals, Some((Provider::Immich, &session.scope)))?;
            let _: Value = session
                .json(
                    self.ctx,
                    "stacks",
                    "POST",
                    Some(json!({"assetIds":[keys[0].asset_id,keys[1].asset_id]})),
                )
                .await?;
            for i in [jpeg, raw] {
                let old = &mut assets[i];
                let fresh = readback.asset(self.ctx, &old.key.asset_id).await?;
                let record = fresh.record(&session.scope, None, None);
                if !unchanged_original(old, &record) {
                    return Err(CONFLICT.into());
                }
                old.revision = record.revision;
                old.immich_parent_revision = record.immich_parent_revision;
                old.immich_stack = record.immich_stack;
                old.immich_stack_membership = record.immich_stack_membership;
            }
            if !paired(&assets[jpeg], &assets[raw]) {
                return Err(CONFLICT.into());
            }
        }
        self.check_content_generation(&source)?;
        Ok(true)
    }
}
