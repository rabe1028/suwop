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

pub(super) fn read_journals(
    c: &suwop_repository::Catalog,
    s: &mut suwop_core::app::CatalogFixture,
) -> Result<(), suwop_repository::StoreError> {
    c.read(|tx|{
        for snapshot in &mut s.snapshots{
            for a in &mut snapshot.assets{
                if let Some(current)=tx.asset(&a.key)?{*a=current;}
            }
        }
        macro_rules! read{($($field:ident),*)=>{$(s.$field=tx.journal_page(None,512)?.into_iter().map(|(_,row)|row.value).collect();)*}}
        read!(protected_entries,apple_visibility_operations,immich_visibility_operations,immich_live_operations,immich_live_unstarted_closures,upload_intents,pending_uploads,pending_edit_pastes,amazon_uploads,metadata_operations,external_imports,pending_trash,pending_apple_trash);
        Ok(())
    })
}

/// Of every shown copy that a scan has read.
#[allow(dead_code, reason = "shared by separate test binaries")]
pub(super) fn listed_facts(
    tx: &suwop_repository::ReadTx<'_>,
) -> Result<
    std::collections::BTreeMap<String, suwop_core::metadata::AssetMetadata>,
    suwop_repository::StoreError,
> {
    let mut known = std::collections::BTreeMap::new();
    for id in 1..200 {
        for member in tx.photo_members(id, true)? {
            if let Some(facts) = tx.copy_facts(&member)?.and_then(|facts| facts.metadata) {
                known.insert(member.asset.key.asset_id, facts);
            }
        }
    }
    Ok(known)
}
