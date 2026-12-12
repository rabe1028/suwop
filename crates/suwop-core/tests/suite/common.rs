use super::fixtures::full_snapshot;
pub(super) use super::fixtures::stored_asset;
use suwop_core::domain::{
    AssetKey, LibrarySnapshot, PhotoResource, Provider, ResourceRole, ScanAccess, StoredAsset,
};

pub(super) const ID: &str = "11111111-1111-4111-8111-111111111111";
pub(super) const SHA: &str = "1111111111111111111111111111111111111111";

pub(super) fn asset(provider: Provider, is_favorite: bool) -> StoredAsset {
    StoredAsset {
        captured_at: Some(10.0),
        modified_at: Some(10.0),
        revision: "before".into(),
        resources: vec![PhotoResource {
            id: "original".into(),
            name: "photo.jpg".into(),
            role: ResourceRole::Image,
            sha1: Some(SHA.into()),
            bytes: Some(12),
        }],
        is_favorite,
        latitude: Some(1.0),
        longitude: Some(2.0),
        ..stored_asset(AssetKey {
            provider,
            scope: if provider == Provider::Apple {
                "apple"
            } else {
                "remote"
            }
            .into(),
            asset_id: ID.into(),
        })
    }
}

pub(super) fn snapshot(asset: StoredAsset, access: ScanAccess) -> LibrarySnapshot {
    let base = full_snapshot(asset.key.provider, asset.key.scope.clone(), 10.0);
    LibrarySnapshot {
        assets: vec![asset],
        access,
        ..base
    }
}

use std::sync::Arc;
use suwop_catalog::Catalog;
use suwop_core::app::{Model, Suwop};

pub(super) struct TestCore {
    core: crux_core::Core<Suwop>,
    pub catalog: Arc<Catalog>,
    pub apple_generation: Arc<std::sync::atomic::AtomicU64>,
}
impl std::ops::Deref for TestCore {
    type Target = crux_core::Core<Suwop>;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}
impl TestCore {
    #[expect(clippy::expect_used, reason = "fixture setup")]
    pub fn new_with(app: Suwop, mut model: Model) -> Self {
        model
            .catalog
            .write(|tx| {
                for snapshot in &model.state.snapshots {
                    let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
                    tx.upsert_assets(scope, &snapshot.assets, suwop_catalog::Upsert::Verified)?;
                    if snapshot.provider == Provider::Apple {
                        tx.set_apple_gate(snapshot.access != ScanAccess::Unavailable)?;
                    }
                }
                for receipt in std::mem::take(&mut model.state.receipts) {
                    tx.fixture_receipt(&receipt)?;
                }
                Ok(())
            })
            .expect("seed catalog");
        Self::resume(app, model)
    }
    pub fn resume(app: Suwop, model: Model) -> Self {
        Self {
            catalog: model.catalog.clone(),
            apple_generation: model.apple_generation.clone(),
            core: crux_core::Core::new_with(app, model),
        }
    }
    pub fn receipt(&self, id: &str) -> Result<suwop_core::domain::TransferReceipt, String> {
        self.catalog
            .read(|tx| tx.receipt(id))
            .map_err(|e| e.to_string())?
            .map(|r| r.value)
            .ok_or_else(|| format!("missing receipt {id}"))
    }
}
