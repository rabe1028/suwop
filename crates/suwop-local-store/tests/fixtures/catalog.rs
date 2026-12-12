use suwop_core::{
    analysis::AnalysisModel,
    app::CatalogFixture,
    domain::{AssetKey, LibrarySnapshot, Provider, ScanAccess, StoredAsset},
};

pub fn model() -> AnalysisModel {
    AnalysisModel {
        name: "fixture".into(),
        version: "1".into(),
        preprocessing: "rgb/l2".into(),
        rendition: "original".into(),
        dimensions: 4,
    }
}
pub fn state(count: u32) -> CatalogFixture {
    CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "test".into(),
        snapshots: vec![LibrarySnapshot {
            provider: Provider::Apple,
            scope: "test".into(),
            scanned_at: Some(0.0),
            access: ScanAccess::Full,
            assets: (0..count)
                .map(|i| StoredAsset {
                    immich_parent_revision: None,
                    immich_visibility: None,
                    immich_stack: suwop_core::domain::ImmichStackState::Unknown,
                    immich_stack_membership: None,
                    apple_visibility: suwop_core::domain::AppleVisibility::Visible,
                    key: AssetKey {
                        provider: Provider::Apple,
                        scope: "test".into(),
                        asset_id: i.to_string(),
                    },
                    name: format!("{i}.jpg"),
                    captured_at: None,
                    modified_at: None,
                    revision: "1".into(),
                    resources: vec![],
                    is_favorite: false,
                    latitude: None,
                    longitude: None,
                    inventory_complete: false,
                    is_offline: false,
                    deletion_blockers: vec![],
                })
                .collect(),
        }],
        ..CatalogFixture::default()
    }
}
