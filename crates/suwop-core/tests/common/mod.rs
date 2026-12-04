use suwop_core::domain::{
    AppleVisibility, AssetKey, ImmichStackState, LibrarySnapshot, Provider, ScanAccess, StoredAsset,
};

pub(super) fn stored_asset(key: AssetKey) -> StoredAsset {
    StoredAsset {
        immich_parent_revision: None,
        immich_visibility: None,
        immich_stack: ImmichStackState::Unknown,
        immich_stack_membership: None,
        apple_visibility: AppleVisibility::Visible,
        key,
        name: "photo.jpg".into(),
        captured_at: None,
        modified_at: None,
        revision: "1".into(),
        resources: vec![],
        is_favorite: false,
        latitude: None,
        longitude: None,
        inventory_complete: true,
        is_offline: false,
        deletion_blockers: vec![],
    }
}

pub(super) fn full_snapshot(provider: Provider, scope: String, scanned_at: f64) -> LibrarySnapshot {
    LibrarySnapshot {
        provider,
        scope,
        assets: vec![],
        access: ScanAccess::Full,
        scanned_at: Some(scanned_at),
    }
}
