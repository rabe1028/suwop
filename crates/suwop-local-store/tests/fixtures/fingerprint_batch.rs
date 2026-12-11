use suwop_core::{
    app::SavedLibrary,
    domain::{PhotoResource, ResourceRole},
};

pub const COUNT: usize = 20;

pub fn prepare(state: &mut SavedLibrary) {
    for asset in &mut state.snapshots[0].assets[..COUNT] {
        asset.resources.push(PhotoResource {
            id: asset.key.asset_id.clone(),
            name: asset.name.clone(),
            role: ResourceRole::Image,
            sha1: None,
            bytes: None,
        });
    }
}

pub fn change(state: &mut SavedLibrary) {
    for asset in &mut state.snapshots[0].assets[..COUNT] {
        asset.resources[0].sha1 = Some("a".repeat(40));
        asset.resources[0].bytes = Some(123_456);
        asset.inventory_complete = true;
    }
}
