use crate::{
    app::{Event, MetadataWriteTargets},
    domain::AssetKey,
};

pub(super) fn blocked(event: &Event, catalog: &suwop_repository::Catalog) -> bool {
    let blocked_keys = |keys: &[AssetKey]| {
        catalog
            .read(|tx| {
                Ok(tx.fences(keys)?.iter().any(|(_, k)| {
                    matches!(
                        k,
                        suwop_repository::fences::FenceKind::MetadataIntentHold
                            | suwop_repository::fences::FenceKind::MetadataInFlight
                    )
                }))
            })
            .unwrap_or(true)
    };
    let blocked_key = |key: &AssetKey| blocked_keys(std::slice::from_ref(key));
    match event.policy().metadata_write_targets {
        MetadataWriteTargets::None => false,
        MetadataWriteTargets::Keys(keys) => blocked_keys(keys),
        MetadataWriteTargets::LiveResources(parents, destinations) => {
            blocked_keys(parents) || destinations.iter().any(|d| blocked_key(&d.key))
        }
        MetadataWriteTargets::MoveReceipt(id) => {
            catalog.read(|tx| tx.receipt(id)).map_or(true, |row| {
                row.is_some_and(|r| {
                    r.value
                        .source
                        .iter()
                        .chain(&r.value.destination)
                        .any(|asset| blocked_key(&asset.key))
                })
            })
        }
        MetadataWriteTargets::RestoreRecord(operation_id) => catalog
            .read(|tx| tx.journal::<crate::metadata::MetadataRecord>(operation_id))
            .map_or(true, |r| r.is_some_and(|r| blocked_keys(&r.value.keys))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::Provider,
        immich_live_writes::{LiveResourceDestination, Placement},
    };

    #[test]
    fn a_pending_metadata_write_blocks_live_resource_placement_on_either_key() {
        let parent = AssetKey {
            provider: Provider::Immich,
            scope: "scope".into(),
            asset_id: "parent".into(),
        };
        let motion = AssetKey {
            asset_id: "motion".into(),
            ..parent.clone()
        };
        let event = Event::PrepareImmichLiveResourcePlacements {
            parents: vec![parent.clone()],
            destinations: vec![LiveResourceDestination {
                key: motion.clone(),
                destination: Placement::Locked,
            }],
            batch_id: "batch".into(),
            predecessor_batch_id: None,
            supersedes_step_ids: vec![],
            grant_id: "grant".into(),
            scene_id: "scene".into(),
        };
        let catalog = crate::session::temporary_catalog();
        assert!(!blocked(&event, &catalog));
        for held in [parent, motion] {
            assert!(
                catalog
                    .write(|tx| tx.set_fences(
                        "intent",
                        suwop_repository::fences::FenceKind::MetadataIntentHold,
                        &[held]
                    ))
                    .is_ok()
            );
            assert!(blocked(&event, &catalog,));
        }
    }
}
