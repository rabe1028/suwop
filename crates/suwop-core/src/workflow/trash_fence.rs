use super::Runtime;
use crate::domain::{AssetKey, Provider, StoredAsset, TransferPhase, TransferReceipt};

/// A source key whose deletion may already have been issued by any receipt
/// (`DeletingSource` or `DeletionUncertain`) is never deleted again, by that
/// receipt or another one. Keys compare in full, so other providers and
/// accounts are unaffected. `Moved` is certain and fences nothing. The fence
/// is never cleared automatically.
pub(super) fn uncertain_source_fence(
    receipts: &[TransferReceipt],
    keys: &[AssetKey],
) -> Result<(), String> {
    if receipts
        .iter()
        .filter(|r| {
            matches!(
                r.phase,
                TransferPhase::DeletingSource | TransferPhase::DeletionUncertain
            )
        })
        .flat_map(|r| &r.source)
        .any(|asset| keys.contains(&asset.key))
    {
        return Err(
            "この写真には削除結果を確認できない移動があります。自動では削除しません。転送元を確認してください。"
                .into(),
        );
    }
    Ok(())
}

impl Runtime<'_> {
    pub(super) fn check_transfer_trash(
        &self,
        assets: &[StoredAsset],
        destination: Option<(Provider, &str)>,
    ) -> Result<(), String> {
        self.catalog
            .read(|tx| tx.check_transfer_trash(assets, destination))
            .map_err(
                |_| "同じ原本のゴミ箱操作の結果を先に確認してください。転送は開始しません。",
            )?;
        self.check_visibility_keys(&assets.iter().map(|a| a.key.clone()).collect::<Vec<_>>())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Provider, TransferIntent};

    fn key(scope: &str) -> AssetKey {
        AssetKey {
            provider: Provider::Immich,
            scope: scope.into(),
            asset_id: "same".into(),
        }
    }

    fn receipt(phase: TransferPhase, source: &AssetKey) -> Result<TransferReceipt, String> {
        let mut receipt: TransferReceipt = serde_json::from_value(serde_json::json!({
            "id": "earlier", "createdAt": 1.0, "phase": phase, "intent": TransferIntent::Move,
            "source": [], "destination": [], "destinationProvider": "apple",
            "destinationScope": "apple", "signatures": []
        }))
        .map_err(|e| e.to_string())?;
        let asset = serde_json::json!({
            "key": source, "name": "photo.jpg", "capturedAt": null, "modifiedAt": null,
            "revision": "r", "resources": [], "isFavorite": false, "latitude": null,
            "longitude": null, "inventoryComplete": true, "isOffline": false,
            "deletionBlockers": []
        });
        receipt
            .source
            .push(serde_json::from_value(asset).map_err(|e| e.to_string())?);
        Ok(receipt)
    }

    const CHECKSUM: &str = "1111111111111111111111111111111111111111";

    fn asset(provider: Provider, scope: &str) -> Result<StoredAsset, String> {
        serde_json::from_value(serde_json::json!({
            "key": {"provider": provider, "scope": scope, "assetID": "same"},
            "name": "photo.jpg", "capturedAt": null, "modifiedAt": null, "revision": "r",
            "resources": [{"id":"0","name":"photo.jpg","role":"image","sha1":CHECKSUM,"bytes":3}],
            "isFavorite": false, "latitude": null, "longitude": null,
            "inventoryComplete": true, "isOffline": false, "deletionBlockers": []
        }))
        .map_err(|e| e.to_string())
    }

    fn pending_trash(scope: &str) -> Result<crate::trash::TrashOperation, String> {
        serde_json::from_value(serde_json::json!({
            "id": "trash", "scope": scope, "action": "trash",
            "assets": [{
                "key": {"provider": "immich", "scope": scope, "assetID": "pending"},
                "name": "photo.jpg", "checksum": CHECKSUM, "mediaType": "image/jpeg",
                "createdAt": "2026-01-01T00:00:00Z", "modifiedAt": "2026-01-01T00:00:00Z",
                "livePhotoVideoId": null
            }]
        }))
        .map_err(|e| e.to_string())
    }

    fn admission(
        assets: &[StoredAsset],
        destination: Option<(Provider, &str)>,
        pending_scope: &str,
    ) -> Result<Result<(), String>, String> {
        let catalog = crate::session::temporary_catalog();
        let pending = pending_trash(pending_scope)?;
        catalog
            .persist_stage(&pending, None)
            .map_err(|e| e.to_string())?
            .authorize(&pending)
            .map_err(|e| e.to_string())?;
        Ok(catalog
            .read(|tx| tx.check_transfer_trash(assets, destination))
            .map_err(|e| e.to_string()))
    }

    #[test]
    fn pending_trash_blocks_the_source_account_and_the_exact_destination_account_only()
    -> Result<(), String> {
        let apple = asset(Provider::Apple, "apple")?;
        assert!(
            admission(
                std::slice::from_ref(&apple),
                Some((Provider::Immich, "b")),
                "b"
            )?
            .is_err()
        );
        assert!(
            admission(
                std::slice::from_ref(&apple),
                Some((Provider::Immich, "c")),
                "b"
            )?
            .is_ok()
        );
        assert!(admission(&[apple], None, "b")?.is_ok());
        let remote = asset(Provider::Immich, "b")?;
        assert!(admission(&[remote], None, "b")?.is_err());
        let mut same_key = asset(Provider::Apple, "apple")?;
        same_key.key = pending_trash("b")?.assets[0].key.clone();
        same_key.resources.clear();
        assert!(admission(&[same_key], None, "b")?.is_err());
        Ok(())
    }

    #[test]
    fn only_possibly_issued_deletions_fence_the_exact_source_key() -> Result<(), String> {
        let fenced = key("remote");
        for phase in [
            TransferPhase::DeletingSource,
            TransferPhase::DeletionUncertain,
        ] {
            let receipts = [receipt(phase, &fenced)?];
            assert!(uncertain_source_fence(&receipts, std::slice::from_ref(&fenced)).is_err());
            // Another account with the same asset ID is independent.
            assert!(uncertain_source_fence(&receipts, &[key("another-account")]).is_ok());
        }
        for phase in [
            TransferPhase::Copying,
            TransferPhase::Copied,
            TransferPhase::Moved,
        ] {
            let receipts = [receipt(phase, &fenced)?];
            assert!(uncertain_source_fence(&receipts, std::slice::from_ref(&fenced)).is_ok());
        }
        Ok(())
    }
}
