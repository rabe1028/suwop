use super::common;
use crux_core::Core;
use serde_json::{Value, json};
use suwop_core::{
    amazon::Connection as AmazonConnection,
    app::{CatalogFixture, ConnectionSettings, TestApp, TestLibrary},
    browser::{GalleryDestinationKey, photo_id},
    connections::{ConnectionName, ImmichConnection},
    domain::{
        AssetKey, LibrarySnapshot, PhotoResource, Presence, Provider, ResourceRole, ScanAccess,
        StoredAsset,
    },
    immich::Version,
};

const SHA1_A: &str = "1111111111111111111111111111111111111111";
const SHA1_B: &str = "2222222222222222222222222222222222222222";

fn settings(credential: &str) -> ConnectionSettings {
    ConnectionSettings {
        address: "https://photos.example/api".into(),
        allow_http: false,
        credential_id: credential.into(),
    }
}

fn scope(owner: char) -> String {
    format!("https://photos.example/api#{}", owner.to_string().repeat(8))
}

fn immich(owner: char, credential: &str) -> ImmichConnection {
    ImmichConnection {
        scope: scope(owner),
        settings: settings(credential),
        version: Version {
            major: 3,
            minor: 2,
            patch: 0,
        },
    }
}

fn amazon(owner: &str, credential: &str) -> AmazonConnection {
    let mut connection =
        AmazonConnection::provisional(credential).unwrap_or_else(|_| unreachable!());
    connection.owner_id = owner.into();
    connection.scope = format!("amazon.co.jp|{owner}");
    connection.root_id = "root".into();
    connection
}

pub(super) fn library() -> CatalogFixture {
    let a = immich('a', "key-a");
    CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        connection: Some(a.settings.clone()),
        immich_connections: vec![a, immich('b', "key-b")],
        amazon_connection: Some(amazon("one", "cookie-one")),
        amazon_connections: vec![amazon("one", "cookie-one"), amazon("two", "cookie-two")],
        ..CatalogFixture::default()
    }
}

fn v11(library: &CatalogFixture) -> Result<Value, String> {
    let mut raw = serde_json::to_value(library).map_err(|e| e.to_string())?;
    raw["schemaVersion"] = json!(11);
    let object = raw.as_object_mut().ok_or("object")?;
    for field in ["immichConnections", "amazonConnections", "connectionNames"] {
        object.remove(field).ok_or("new field")?;
    }
    Ok(raw)
}

#[test]
fn v11_catalog_migrates_carrying_amazon_clearing_immich_and_keeping_catalogs() -> Result<(), String>
{
    let mut old = library();
    old.snapshots.push(super::fixtures::full_snapshot(
        Provider::Immich,
        scope('a'),
        1.0,
    ));
    let migrated = suwop_core::app::CatalogFixture::decode_archive(v11(&old)?)?;
    assert_eq!(migrated.schema_version, 12);
    assert!(migrated.connection.is_none());
    assert!(migrated.immich_connections.is_empty());
    assert!(migrated.connection_names.is_empty());
    assert_eq!(migrated.amazon_connections.len(), 1);
    assert_eq!(
        serde_json::to_value(&migrated.amazon_connections[0]).map_err(|e| e.to_string())?,
        serde_json::to_value(&migrated.amazon_connection).map_err(|e| e.to_string())?
    );
    assert_eq!(migrated.amazon_connections[0].scope, "amazon.co.jp|one");
    assert_eq!(migrated.snapshots.len(), 1);
    Ok(())
}

#[test]
fn v11_catalog_without_connections_migrates_to_empty_rosters() -> Result<(), String> {
    let mut old = library();
    old.connection = None;
    old.amazon_connection = None;
    let migrated = suwop_core::app::CatalogFixture::decode_archive(v11(&old)?)?;
    assert!(migrated.amazon_connections.is_empty());
    assert!(migrated.immich_connections.is_empty());
    Ok(())
}

#[test]
fn rosters_and_names_round_trip_through_json_and_migration() -> Result<(), String> {
    let mut saved = library();
    saved.connection_names.push(ConnectionName {
        key: GalleryDestinationKey {
            provider: Provider::Immich,
            scope: scope('b'),
        },
        name: "Family".into(),
    });
    let raw = serde_json::to_value(&saved).map_err(|e| e.to_string())?;
    let restored = suwop_core::app::CatalogFixture::decode_archive(raw.clone())?;
    assert_eq!(
        serde_json::to_value(&restored).map_err(|e| e.to_string())?,
        raw
    );
    assert_eq!(
        raw["immichConnections"][1]["settings"]["credentialID"],
        "key-b"
    );
    assert_eq!(raw["connectionNames"][0]["key"]["scope"], scope('b'));
    Ok(())
}

#[test]
fn roster_invariants_are_enforced_on_load() -> Result<(), String> {
    type Corrupt = fn(&mut CatalogFixture);
    let cases: [(&str, Corrupt); 11] = [
        ("active Immich without a roster entry", |s| {
            s.immich_connections.clear();
        }),
        ("active Immich credential differs from its entry", |s| {
            s.connection = Some(settings("other-key"));
        }),
        ("active Immich address differs from its entry", |s| {
            if let Some(active) = &mut s.connection {
                active.allow_http = true;
            }
        }),
        ("two Immich entries with the active settings", |s| {
            let mut copy = immich('c', "key-a");
            copy.settings = s.immich_connections[0].settings.clone();
            s.immich_connections.push(copy);
        }),
        ("duplicate Immich scope", |s| {
            let mut copy = immich('a', "key-z");
            copy.scope = s.immich_connections[0].scope.clone();
            s.immich_connections.push(copy);
        }),
        ("active Amazon without a roster entry", |s| {
            s.amazon_connections.retain(|c| c.owner_id != "one");
        }),
        ("active Amazon credential differs from its entry", |s| {
            if let Some(active) = &mut s.amazon_connection {
                active.credential_id = "another-cookie".into();
            }
        }),
        ("duplicate Amazon scope", |s| {
            s.amazon_connections.push(amazon("two", "cookie-three"));
        }),
        ("duplicate connection name key", |s| {
            for name in ["One", "Two"] {
                s.connection_names.push(ConnectionName {
                    key: GalleryDestinationKey {
                        provider: Provider::Immich,
                        scope: scope('b'),
                    },
                    name: name.into(),
                });
            }
        }),
        ("name for an unregistered account", |s| {
            s.connection_names.push(ConnectionName {
                key: GalleryDestinationKey {
                    provider: Provider::Immich,
                    scope: scope('z'),
                },
                name: "Gone".into(),
            });
        }),
        ("name for the Apple library", |s| {
            s.connection_names.push(ConnectionName {
                key: GalleryDestinationKey {
                    provider: Provider::Apple,
                    scope: s.apple_scope.clone(),
                },
                name: "Phone".into(),
            });
        }),
    ];
    for (name, corrupt) in cases {
        let mut saved = library();
        corrupt(&mut saved);
        let raw = serde_json::to_value(&saved).map_err(|e| e.to_string())?;
        assert!(
            suwop_core::app::CatalogFixture::decode_archive(raw).is_err(),
            "{name}"
        );
    }
    suwop_core::app::CatalogFixture::decode_archive(
        serde_json::to_value(library()).map_err(|e| e.to_string())?,
    )?;
    Ok(())
}

#[test]
fn an_inactive_roster_without_an_active_account_is_valid() -> Result<(), String> {
    let mut saved = library();
    saved.connection = None;
    saved.amazon_connection = None;
    suwop_core::app::CatalogFixture::decode_archive(
        serde_json::to_value(saved).map_err(|e| e.to_string())?,
    )?;
    Ok(())
}

fn core_with(state: CatalogFixture) -> Core<TestApp> {
    super::common::seeded_core(
        TestApp,
        TestLibrary {
            state,
            model: suwop_core::app::Model {
                ready: true,
                ..suwop_core::app::Model::default()
            },
        },
    )
}

fn asset(provider: Provider, scope: &str, checksum: &str) -> StoredAsset {
    StoredAsset {
        name: "image.jpg".into(),
        captured_at: Some(10.0),
        resources: vec![PhotoResource {
            id: "0".into(),
            name: "image.jpg".into(),
            role: ResourceRole::Image,
            sha1: Some(checksum.into()),
            bytes: Some(12),
        }],
        ..common::stored_asset(AssetKey {
            provider,
            scope: scope.into(),
            asset_id: "same".into(),
        })
    }
}

fn snapshot(
    provider: Provider,
    scope: &str,
    checksum: &str,
    access: ScanAccess,
) -> LibrarySnapshot {
    LibrarySnapshot {
        provider,
        scope: scope.into(),
        assets: vec![asset(provider, scope, checksum)],
        access,
        scanned_at: Some(10.0),
    }
}

#[test]
fn gallery_destinations_carry_the_saved_label_only_for_the_exact_account() {
    let mut state = library();
    state.snapshots = vec![
        snapshot(Provider::Immich, &scope('a'), SHA1_A, ScanAccess::Full),
        snapshot(Provider::Immich, &scope('b'), SHA1_A, ScanAccess::Full),
        snapshot(
            Provider::Amazon,
            "amazon.co.jp|one",
            SHA1_A,
            ScanAccess::Full,
        ),
    ];
    state.connection_names = vec![
        ConnectionName {
            key: GalleryDestinationKey {
                provider: Provider::Immich,
                scope: scope('b'),
            },
            name: "Family".into(),
        },
        ConnectionName {
            key: GalleryDestinationKey {
                provider: Provider::Amazon,
                scope: scope('a'),
            },
            name: "Never matches".into(),
        },
    ];
    let labels: Vec<_> = Core::new_with(
        TestApp,
        TestLibrary {
            state,
            model: suwop_core::app::Model {
                ready: true,
                ..Default::default()
            },
        },
    )
    .view()
    .gallery_destinations
    .into_iter()
    .map(|d| (d.key.provider, d.key.scope, d.label))
    .collect();
    assert_eq!(
        labels,
        vec![
            (Provider::Immich, scope('a'), None),
            (Provider::Immich, scope('b'), Some("Family".into())),
            (Provider::Amazon, "amazon.co.jp|one".into(), None),
        ]
    );
}

fn presence(snapshots: &[LibrarySnapshot]) -> Vec<Presence> {
    suwop_core::domain::catalog(snapshots, &[])
        .into_iter()
        .map(|photo| photo.presence)
        .collect()
}

#[test]
fn two_accounts_of_one_provider_are_multiple_only_when_current_and_checksums_equal() {
    let (a, b) = (scope('a'), scope('b'));
    let equal = vec![
        snapshot(Provider::Immich, &a, SHA1_A, ScanAccess::Full),
        snapshot(Provider::Immich, &b, SHA1_A, ScanAccess::Full),
    ];
    assert_eq!(presence(&equal), [Presence::Multiple]);

    let limited = vec![
        snapshot(Provider::Immich, &a, SHA1_A, ScanAccess::Full),
        snapshot(Provider::Immich, &b, SHA1_A, ScanAccess::Limited),
    ];
    assert_eq!(presence(&limited), [Presence::Multiple]);

    let unavailable = vec![
        snapshot(Provider::Immich, &a, SHA1_A, ScanAccess::Full),
        snapshot(Provider::Immich, &b, SHA1_A, ScanAccess::Unavailable),
    ];
    assert_eq!(presence(&unavailable), [Presence::Unverified]);

    let mut never_scanned = snapshot(Provider::Immich, &b, SHA1_A, ScanAccess::Full);
    never_scanned.scanned_at = None;
    assert_eq!(
        presence(&[
            snapshot(Provider::Immich, &a, SHA1_A, ScanAccess::Full),
            never_scanned
        ]),
        [Presence::Unverified]
    );

    let mut differing = snapshot(Provider::Immich, &b, SHA1_A, ScanAccess::Full);
    differing.assets[0].resources.push(PhotoResource {
        id: "1".into(),
        name: "image.dng".into(),
        role: ResourceRole::Image,
        sha1: Some(SHA1_B.into()),
        bytes: Some(12),
    });
    assert_eq!(
        presence(&[
            snapshot(Provider::Immich, &a, SHA1_A, ScanAccess::Full),
            differing
        ]),
        [Presence::Unverified]
    );
}

#[test]
fn two_amazon_accounts_and_apple_with_equal_copies_are_multiple() {
    let snapshots = vec![
        snapshot(Provider::Apple, "apple", SHA1_A, ScanAccess::Full),
        snapshot(
            Provider::Amazon,
            "amazon.co.jp|one",
            SHA1_A,
            ScanAccess::Full,
        ),
        snapshot(
            Provider::Amazon,
            "amazon.co.jp|two",
            SHA1_A,
            ScanAccess::Full,
        ),
    ];
    assert_eq!(presence(&snapshots), [Presence::Multiple]);
}

#[test]
fn previews_are_available_for_every_registered_account_and_not_for_unregistered_ones()
-> Result<(), String> {
    let mut state = library();
    state.snapshots = vec![
        snapshot(Provider::Immich, &scope('a'), SHA1_A, ScanAccess::Full),
        snapshot(Provider::Immich, &scope('b'), SHA1_A, ScanAccess::Full),
        snapshot(
            Provider::Amazon,
            "amazon.co.jp|one",
            SHA1_A,
            ScanAccess::Full,
        ),
        snapshot(
            Provider::Amazon,
            "amazon.co.jp|two",
            SHA1_A,
            ScanAccess::Full,
        ),
    ];
    let disabled = |state: CatalogFixture| -> Result<Vec<String>, String> {
        let view = core_with(state).view();
        let photo = view.photos.first().ok_or("photo")?;
        let choices = view
            .preview_choices
            .get(&photo_id(photo))
            .ok_or("choices")?;
        Ok(choices
            .iter()
            .filter(|choice| choice.disabled_reason.is_some())
            .map(|choice| choice.key.scope.clone())
            .collect())
    };
    assert_eq!(disabled(state.clone())?, Vec::<String>::new());
    state.immich_connections.retain(|c| c.scope != scope('b'));
    state.amazon_connections.retain(|c| c.owner_id != "two");
    let mut unregistered = disabled(state)?;
    unregistered.sort();
    assert_eq!(unregistered, ["amazon.co.jp|two".to_owned(), scope('b')]);
    Ok(())
}

#[test]
fn a_roster_without_an_active_session_still_enables_transfers() {
    let core_with = |state| {
        common::TestCore::catalog_only(TestLibrary {
            state,
            model: suwop_core::app::Model {
                ..suwop_core::app::Model::default()
            },
        })
    };
    let mut state = CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        ..CatalogFixture::default()
    };
    assert!(!core_with(state.clone()).view().can_transfer);
    state.immich_connections = vec![immich('a', "key-a")];
    assert!(core_with(state.clone()).view().can_transfer);
    state.immich_connections.clear();
    state.amazon_connections = vec![amazon("one", "cookie-one")];
    assert!(core_with(state).view().can_transfer);
}
