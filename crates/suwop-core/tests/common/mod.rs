use suwop_core::domain::{
    AppleVisibility, AssetKey, ImmichStackState, LibrarySnapshot, Provider, ScanAccess, StoredAsset,
};
use suwop_core::editing::{ColorAdjustments, ImageTransform, PixelCrop, PixelSize};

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

pub(super) trait ImmichEditFixture {
    fn immich_actions(self, size: PixelSize) -> Result<Vec<serde_json::Value>, String>;
}

impl ImmichEditFixture for ImageTransform {
    fn immich_actions(self, size: PixelSize) -> Result<Vec<serde_json::Value>, String> {
        self.validate(size)?;
        if self.color != ColorAdjustments::default() {
            return Err("Immichへの明るさ・色・フィルターの保存には未対応です。".into());
        }
        let mut actions = Vec::new();
        if self.crop != PixelCrop::full(size) {
            actions.push(serde_json::json!({"action":"crop","parameters":self.crop}));
        }
        if self.clockwise_quarter_turns != 0 {
            actions.push(serde_json::json!({"action":"rotate","parameters":{
                "angle":u32::from(self.clockwise_quarter_turns) * 90
            }}));
        }
        if self.flip_horizontal {
            actions.push(serde_json::json!({"action":"mirror","parameters":{"axis":"horizontal"}}));
        }
        Ok(actions)
    }
}
