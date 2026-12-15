use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    browser::{GalleryDestination, GalleryDestinationKey, photo_id},
    domain::{Provider, UnifiedPhoto},
    privacy::PublishedLibrary,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TransferTarget {
    pub provider: Provider,
    pub connection: Option<GalleryDestinationKey>,
    pub scoped_transfer: bool,
    pub accepts_move: bool,
}

fn configured(library: &PublishedLibrary) -> BTreeMap<GalleryDestinationKey, bool> {
    let mut configured = BTreeMap::new();
    for connection in &library.immich_connections {
        configured.insert(
            GalleryDestinationKey {
                provider: Provider::Immich,
                scope: connection.scope.clone(),
            },
            library.connection.as_ref().is_some_and(|active| {
                crate::connections::same_settings(active, &connection.settings)
            }),
        );
    }
    for connection in &library.amazon_connections {
        configured.insert(
            GalleryDestinationKey {
                provider: Provider::Amazon,
                scope: connection.scope.clone(),
            },
            false,
        );
    }
    if !library.apple_scope.is_empty() {
        configured.insert(
            GalleryDestinationKey {
                provider: Provider::Apple,
                scope: library.apple_scope.clone(),
            },
            true,
        );
    }
    configured
}
pub(crate) fn move_sources(
    library: &PublishedLibrary,
    photos: &[UnifiedPhoto],
) -> BTreeMap<String, Vec<GalleryDestinationKey>> {
    let configured = configured(library);
    let move_connections: Vec<_> = configured
        .iter()
        .filter(|(_, allows_move)| **allows_move)
        .map(|(key, _)| key.clone())
        .collect();
    let mut move_sources = BTreeMap::new();
    if move_connections.len() > 1 {
        for photo in photos {
            let eligible: Vec<_> = move_connections
                .iter()
                .filter(|connection| {
                    let mut assets = photo.assets.iter().filter(|asset| {
                        asset.key.provider == connection.provider
                            && asset.key.scope == connection.scope
                    });
                    assets.next().is_some_and(|first| {
                        first.deletion_blockers.is_empty()
                            && assets.all(|asset| asset.deletion_blockers.is_empty())
                    })
                })
                .cloned()
                .collect();
            if !eligible.is_empty() {
                move_sources.insert(photo_id(photo), eligible);
            }
        }
    }
    move_sources
}
pub(crate) fn project(
    library: &PublishedLibrary,
    photos: &[UnifiedPhoto],
    gallery: &[GalleryDestination],
) -> (
    Vec<TransferTarget>,
    BTreeMap<String, Vec<GalleryDestinationKey>>,
) {
    let mut configured = configured(library);
    let registered: BTreeSet<_> = configured.keys().map(|key| key.provider).collect();
    let ordered = gallery
        .iter()
        .filter_map(|destination| {
            configured
                .remove(&destination.key)
                .map(|movable| (destination.key.clone(), movable))
        })
        .collect::<Vec<_>>();
    let mut remaining: Vec<_> = configured.into_iter().collect();
    remaining.sort_by_key(|(key, _)| match key.provider {
        Provider::Immich => 0,
        Provider::Amazon => 1,
        Provider::Apple => 2,
    });
    let targets = ordered
        .into_iter()
        .chain(remaining)
        .map(|(key, accepts_move)| TransferTarget {
            provider: key.provider,
            scoped_transfer: key.provider != Provider::Apple,
            connection: Some(key),
            accepts_move,
        })
        .chain(
            [Provider::Immich, Provider::Amazon]
                .into_iter()
                .filter(|provider| !registered.contains(provider))
                .map(|provider| TransferTarget {
                    provider,
                    scoped_transfer: false,
                    connection: None,
                    accepts_move: false,
                }),
        )
        .collect();
    (targets, move_sources(library, photos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::ConnectionSettings,
        connections::ImmichConnection,
        domain::{AppleVisibility, AssetKey, ImmichStackState, Presence, StoredAsset},
        immich::Version,
    };

    fn connection(scope: &str) -> ImmichConnection {
        ImmichConnection {
            scope: scope.into(),
            settings: ConnectionSettings {
                address: "https://photos.example".into(),
                credential_id: scope.into(),
                allow_http: false,
            },
            version: Version {
                major: 3,
                minor: 0,
                patch: 0,
            },
        }
    }

    fn asset(provider: Provider, scope: &str, id: &str) -> StoredAsset {
        StoredAsset {
            key: AssetKey {
                provider,
                scope: scope.into(),
                asset_id: id.into(),
            },
            apple_visibility: AppleVisibility::Visible,
            immich_visibility: None,
            immich_parent_revision: None,
            immich_stack: ImmichStackState::Unknown,
            immich_stack_membership: None,
            name: String::new(),
            captured_at: None,
            modified_at: None,
            revision: String::new(),
            resources: vec![],
            is_favorite: false,
            latitude: None,
            longitude: None,
            inventory_complete: true,
            is_offline: false,
            deletion_blockers: vec![],
        }
    }

    #[test]
    fn move_uses_active_connections_and_requires_every_source_copy_to_be_deletable() {
        let active = connection("active");
        let library = PublishedLibrary {
            apple_scope: "local".into(),
            connection: Some(active.settings.clone()),
            immich_connections: vec![connection("inactive"), active],
            amazon_connections: vec![crate::amazon::Connection {
                credential_id: "amazon".into(),
                owner_id: "owner".into(),
                scope: "amazon".into(),
                root_id: "root".into(),
                content_authorization: None,
                ordinary_guard: None,
            }],
            ..Default::default()
        };
        let photo = UnifiedPhoto {
            assets: vec![
                asset(Provider::Apple, "local", "a"),
                asset(Provider::Apple, "local", "b"),
                asset(Provider::Immich, "active", "c"),
                asset(Provider::Immich, "inactive", "d"),
                asset(Provider::Amazon, "amazon", "e"),
            ],
            presence: Presence::Multiple,
        };
        let (targets, sources) = project(&library, std::slice::from_ref(&photo), &[]);
        assert_eq!(
            targets
                .iter()
                .map(|target| {
                    (
                        target.connection.as_ref().map(|key| key.scope.as_str()),
                        target.accepts_move,
                        target.scoped_transfer,
                    )
                })
                .collect::<Vec<_>>(),
            vec![
                (Some("active"), true, true),
                (Some("inactive"), false, true),
                (Some("amazon"), false, true),
                (Some("local"), true, false),
            ]
        );
        let id = photo_id(&photo);
        assert_eq!(
            sources[&id]
                .iter()
                .map(|key| key.provider)
                .collect::<Vec<_>>(),
            vec![Provider::Apple, Provider::Immich]
        );
        let mut blocked = photo;
        blocked.assets[1]
            .deletion_blockers
            .push("コピーのみ".into());
        let (_, sources) = project(&library, &[blocked], &[]);
        assert_eq!(sources[&id].len(), 1);
        assert_eq!(sources[&id][0].scope, "active");
    }

    #[test]
    fn unconfigured_providers_keep_copy_buttons_but_cannot_offer_move() {
        let library = PublishedLibrary {
            apple_scope: "local".into(),
            ..Default::default()
        };
        let photo = UnifiedPhoto {
            assets: vec![asset(Provider::Apple, "local", "a")],
            presence: Presence::AppleOnly,
        };
        let (targets, sources) = project(&library, &[photo], &[]);
        assert_eq!(
            targets
                .iter()
                .filter(|target| target.connection.is_none())
                .map(|target| (target.provider, target.accepts_move, target.scoped_transfer))
                .collect::<Vec<_>>(),
            vec![
                (Provider::Immich, false, false),
                (Provider::Amazon, false, false)
            ]
        );
        assert!(sources.is_empty());
    }
}
