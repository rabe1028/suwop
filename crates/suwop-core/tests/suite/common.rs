use suwop_core::domain::{
    AppleVisibility, AssetKey, ImmichStackState, LibrarySnapshot, PhotoResource, Provider,
    ResourceRole, ScanAccess, StoredAsset,
};

pub(super) const ID: &str = "11111111-1111-4111-8111-111111111111";
pub(super) const SHA: &str = "1111111111111111111111111111111111111111";

pub(super) fn asset(provider: Provider, is_favorite: bool) -> StoredAsset {
    StoredAsset {
        immich_parent_revision: None,
        immich_visibility: None,
        immich_stack: ImmichStackState::Unknown,
        immich_stack_membership: None,
        apple_visibility: AppleVisibility::Visible,
        key: AssetKey {
            provider,
            scope: if provider == Provider::Apple {
                "apple"
            } else {
                "remote"
            }
            .into(),
            asset_id: ID.into(),
        },
        name: "photo.jpg".into(),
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
        inventory_complete: true,
        is_offline: false,
        deletion_blockers: vec![],
    }
}

pub(super) fn snapshot(asset: StoredAsset, access: ScanAccess) -> LibrarySnapshot {
    LibrarySnapshot {
        provider: asset.key.provider,
        scope: asset.key.scope.clone(),
        assets: vec![asset],
        access,
        scanned_at: Some(10.0),
    }
}
