//! Two explicit, independently journaled trash operations. A remote readback
//! is necessary but never sufficient for a `PhotoKit` deletion. Neither an
//! interrupted operation nor a Move/Copy receipt can start the second leg.
use super::{CatalogAccess, Runtime};
use crate::{
    domain::{AssetKey, Provider, ResourceRole, StoredAsset, normalize_sha1},
    immich::valid_id,
    trash::{TrashAction, validate_ordinary_apple_trash},
};
use std::collections::{BTreeMap, BTreeSet};

const MISMATCH: &str = "両方から削除するには、写真ごとに Apple Photos と Immich の全原本が照合済みで一致している必要があります。";
const PARTIAL: &str = "Immich のゴミ箱への移動は確認済みです。";

fn keys(assets: &[StoredAsset]) -> Vec<AssetKey> {
    assets.iter().map(|a| a.key.clone()).collect()
}

// Compare each complete display group, not the union of a multi-selection.
// Hints, name/date joins, stacks and matching only the JPEG never qualify.
fn originals(assets: &[StoredAsset]) -> Result<BTreeMap<String, ResourceRole>, String> {
    let mut result = BTreeMap::new();
    for asset in assets {
        if !asset.fingerprints_complete() || !asset.content_visible() {
            return Err(MISMATCH.into());
        }
        for resource in asset.originals() {
            let checksum = normalize_sha1(resource.sha1.as_deref()).ok_or(MISMATCH)?;
            if resource.role == ResourceRole::LiveVideo
                || result.insert(checksum, resource.role).is_some()
            {
                return Err(MISMATCH.into());
            }
        }
    }
    if result.is_empty() {
        return Err(MISMATCH.into());
    }
    Ok(result)
}

fn same_apple(expected: &[StoredAsset], actual: &[StoredAsset]) -> Result<(), String> {
    crate::trash::validate_apple_trash(expected, actual)?;
    for asset in expected {
        let current = actual.iter().find(|a| a.key == asset.key).ok_or(MISMATCH)?;
        for (left, right) in asset.resources.iter().zip(&current.resources) {
            if left.role.is_original()
                && (normalize_sha1(left.sha1.as_deref()).is_none()
                    || normalize_sha1(left.sha1.as_deref())
                        != normalize_sha1(right.sha1.as_deref())
                    || matches!((left.bytes, right.bytes), (Some(a),Some(b)) if a != b))
            {
                return Err(MISMATCH.into());
            }
        }
    }
    Ok(())
}

impl Runtime<'_> {
    fn paired_selection(&self, selected: &[AssetKey]) -> Result<Vec<StoredAsset>, String> {
        let unique: BTreeSet<_> = selected.iter().cloned().collect();
        if unique.len() != selected.len() || unique.is_empty() {
            return Err(MISMATCH.into());
        }
        self.check_content_generation(selected)?;
        self.check_content_keys(selected)?;
        let groups = self
            .catalog
            .read(|tx| {
                let mut groups = BTreeMap::new();
                for key in selected {
                    let id = tx
                        .visible_id(key, true)?
                        .ok_or(suwop_repository::StoreError::Stale)?;
                    if let std::collections::btree_map::Entry::Vacant(entry) = groups.entry(id) {
                        entry.insert(tx.photo_members(id, true)?);
                    }
                }
                Ok(groups)
            })
            .map_err(|_| MISMATCH)?;
        let mut apple = Vec::new();
        for members in groups.into_values() {
            let mut local = Vec::new();
            let mut remote = Vec::new();
            for member in members {
                let asset = member.asset;
                if !member.operable || !unique.contains(&asset.key) {
                    return Err(MISMATCH.into());
                }
                match asset.key.provider {
                    Provider::Apple => local.push(asset),
                    Provider::Immich if asset.originals().count() == 1 => remote.push(asset),
                    _ => return Err(MISMATCH.into()),
                }
            }
            if originals(&local)? != originals(&remote)? {
                return Err(MISMATCH.into());
            }
            apple.extend(local);
        }
        Ok(apple)
    }

    pub(super) async fn verify_both_originals(
        &mut self,
        expected: &[StoredAsset],
        id: &str,
    ) -> Result<Vec<StoredAsset>, String> {
        let local = keys(expected);
        let facts = self.inspect_apple_trash(&local).await?;
        validate_ordinary_apple_trash(expected, &facts.assets)?;
        let exported = self.export_for_trash(&local, id, expected).await?;
        same_apple(expected, &exported)?;
        Ok(exported)
    }

    pub(super) async fn validate_both_before_submit(
        &self,
        expected: &[StoredAsset],
        remote: &[AssetKey],
    ) -> Result<(), String> {
        let mut selected = keys(expected);
        let fresh = self.inspect_apple_trash(&selected).await?;
        validate_ordinary_apple_trash(expected, &fresh.assets)?;
        self.check_keys(&selected)?;
        self.current_assets(&selected, CatalogAccess::Full)?;
        selected.extend_from_slice(remote);
        same_apple(expected, &self.paired_selection(&selected)?)
    }

    pub(super) async fn trash_both(
        &mut self,
        selected: &[AssetKey],
        id: &str,
    ) -> Result<String, String> {
        valid_id(id)?;
        if self.records.pending_apple_trash.iter().any(|o| o.id == id) {
            return Err("削除記録の結果を先に確認してください。".into());
        }
        self.ensure_session().await?;
        let apple = self.paired_selection(selected)?;
        let local = keys(&apple);
        let remote: Vec<_> = selected
            .iter()
            .filter(|key| key.provider == Provider::Immich)
            .cloned()
            .collect();
        self.check_keys(&local)?;
        self.current_assets(&local, CatalogAccess::Full)?;
        self.check_keys(&remote)?;
        self.current_assets(&remote, CatalogAccess::Full)?;
        let Some((operation, verified)) =
            Box::pin(self.trash_immich(&remote, TrashAction::Trash, id, Some(&apple))).await?
        else {
            return Ok("両方の削除をキャンセルしました。".into());
        };
        let result = Box::pin(self.trash_apple(&local, id, Some((&operation, &verified)))).await;
        match result {
            Ok(status) => Ok(format!("{PARTIAL}{status}")),
            Err(error) => Err(format!(
                "{PARTIAL}Apple Photos 側の結果を確認してください。{error}"
            )),
        }
    }
}
