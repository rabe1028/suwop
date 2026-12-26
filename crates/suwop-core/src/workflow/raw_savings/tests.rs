use super::{
    ALBUM, Album, Inspection, STACK, STALE, validate_submission, verify_apple, verify_stack,
};
use crate::domain::{
    AppleFacts, AppleVisibility, AssetKey, FileSignature, ImmichStackMembership, ImmichStackState,
    PhotoResource, Provider, ResourceRole, StoredAsset, TransferBundle, TransferFile,
};
use serde_json::json;
use suwop_catalog::model::ImmichVisibility;

fn jpeg() -> PhotoResource {
    PhotoResource {
        id: "jpeg-resource".into(),
        name: "IMG_0948.JPG".into(),
        role: ResourceRole::Image,
        sha1: Some("1".repeat(40)),
        bytes: Some(2_000_000),
    }
}

fn raw() -> PhotoResource {
    PhotoResource {
        id: "raw-resource".into(),
        name: "IMG_0948.CR3".into(),
        role: ResourceRole::RawImage,
        sha1: Some("2".repeat(40)),
        bytes: Some(25_000_000),
    }
}

fn asset(provider: Provider, id: &str, resources: Vec<PhotoResource>) -> StoredAsset {
    let apple = provider == Provider::Apple;
    StoredAsset {
        immich_parent_revision: None,
        immich_visibility: (!apple).then_some(ImmichVisibility::Timeline),
        immich_stack: ImmichStackState::Unknown,
        immich_stack_membership: None,
        apple_visibility: if apple {
            AppleVisibility::Visible
        } else {
            AppleVisibility::Unknown
        },
        key: AssetKey {
            provider,
            scope: if apple {
                "photo-library"
            } else {
                "server/account"
            }
            .into(),
            asset_id: id.into(),
        },
        name: resources[0].name.clone(),
        captured_at: Some(1_766_736_000.0),
        modified_at: None,
        revision: format!("{id}-revision"),
        resources,
        is_favorite: true,
        latitude: Some(35.0),
        longitude: Some(139.0),
        inventory_complete: true,
        is_offline: false,
        deletion_blockers: vec![],
    }
}

fn apple_facts(id: &str, resources: Vec<PhotoResource>) -> AppleFacts {
    AppleFacts {
        asset: asset(Provider::Apple, id, resources),
        full_access: true,
        can_delete: true,
        burst: false,
        shared: false,
        live: false,
    }
}

fn inspection() -> Inspection {
    Inspection {
        source: apple_facts("old/L0/001", vec![jpeg(), raw()]),
        replacement: None,
        jpeg: true,
        albums: vec![Album {
            id: "album/L0/001".into(),
            editable: true,
            smart: false,
            source: Some(3),
            replacement: None,
            order: "a".repeat(64),
        }],
    }
}

fn with_replacement() -> Inspection {
    let mut input = inspection();
    let mut resource = jpeg();
    resource.name = "Suwop-1bf0652f-c2d2-4316-bd38-7636fca5cca0.JPG".into();
    input.replacement = Some(apple_facts("new/L0/001", vec![resource]));
    input.albums[0].replacement = Some(4);
    input
}

fn check_submission(expected: &Inspection, fresh: &Inspection) -> Result<(), String> {
    validate_submission(&json!({ "expected": expected, "fresh": fresh }).to_string())
}

#[test]
fn inspection_requires_full_access_and_one_jpeg_and_one_raw() {
    let expected = inspection();
    assert_eq!(expected.validate(), Ok(()));

    let mut fresh = expected.clone();
    fresh.source.full_access = false;
    assert_eq!(fresh.validate(), Err(STALE.into()));

    let mut fresh = expected.clone();
    fresh.source.asset.resources[1].role = ResourceRole::Image;
    assert_eq!(fresh.validate(), Err(STALE.into()));

    let mut fresh = expected;
    fresh.jpeg = false;
    assert_eq!(fresh.validate(), Err(STALE.into()));
}

#[test]
fn inspection_requires_editable_regular_albums() {
    let expected = inspection();
    let mut fresh = expected.clone();
    fresh.albums[0].editable = false;
    assert_eq!(fresh.validate(), Err(ALBUM.into()));

    let mut fresh = expected;
    fresh.albums[0].smart = true;
    assert_eq!(fresh.validate(), Err(ALBUM.into()));
}

#[test]
fn inspection_requires_distinct_replacement_with_original_metadata_and_album_position()
-> Result<(), String> {
    let before = inspection();
    let expected = with_replacement();
    assert_eq!(expected.follows(&before), Ok(()));

    let mut fresh = expected.clone();
    let replacement = fresh.replacement.as_mut().ok_or("replacement missing")?;
    replacement.asset.key.clone_from(&before.source.asset.key);
    assert_eq!(fresh.validate(), Err(STALE.into()));

    let mut fresh = expected.clone();
    let replacement = fresh.replacement.as_mut().ok_or("replacement missing")?;
    replacement.asset.latitude = None;
    assert_eq!(fresh.validate(), Err(STALE.into()));

    let mut fresh = expected;
    fresh.albums[0].replacement = Some(5);
    assert_eq!(fresh.validate(), Err(ALBUM.into()));
    Ok(())
}

#[test]
fn submission_rejects_metadata_album_and_replacement_races() -> Result<(), String> {
    let expected = with_replacement();
    assert_eq!(check_submission(&expected, &expected), Ok(()));

    // Both Apple assets individually agree, but the inspected metadata is stale.
    let mut fresh = expected.clone();
    fresh.source.asset.is_favorite = false;
    let replacement = fresh.replacement.as_mut().ok_or("replacement missing")?;
    replacement.asset.is_favorite = false;
    assert_eq!(check_submission(&expected, &fresh), Err(STALE.into()));

    let mut fresh = expected.clone();
    fresh.albums[0].order = "b".repeat(64);
    assert_eq!(check_submission(&expected, &fresh), Err(ALBUM.into()));

    let mut fresh = expected.clone();
    fresh.albums.clear();
    assert_eq!(check_submission(&expected, &fresh), Err(ALBUM.into()));

    let mut fresh = expected.clone();
    let replacement = fresh.replacement.as_mut().ok_or("replacement missing")?;
    replacement.asset.revision = "new-revision-since-inspection".into();
    assert_eq!(check_submission(&expected, &fresh), Err(STALE.into()));
    Ok(())
}

fn transfer_file(resource: PhotoResource) -> TransferFile {
    TransferFile {
        path: format!("/staged/{}", resource.name),
        signature: FileSignature {
            sha256: if resource.role == ResourceRole::Image {
                "a"
            } else {
                "b"
            }
            .repeat(64),
            bytes: resource.bytes.unwrap_or_default(),
        },
        resource,
    }
}

fn stack() -> TransferBundle {
    let member = ImmichStackMembership {
        id: "existing-stack".into(),
        primary_asset_id: "jpeg-asset".into(),
        asset_count: 2,
    };
    let mut jpeg_asset = asset(Provider::Immich, "jpeg-asset", vec![jpeg()]);
    let mut raw_asset = asset(Provider::Immich, "raw-asset", vec![raw()]);
    for member_asset in [&mut jpeg_asset, &mut raw_asset] {
        member_asset.immich_stack = ImmichStackState::Stacked;
        member_asset.immich_stack_membership = Some(member.clone());
    }
    TransferBundle {
        assets: vec![jpeg_asset, raw_asset],
        files: vec![transfer_file(jpeg()), transfer_file(raw())],
    }
}

#[test]
fn immich_verification_requires_the_same_visible_two_member_stack() -> Result<(), String> {
    let expected = stack();
    let jpeg = &expected.files[0].signature;
    let raw = &expected.files[1].signature;
    assert_eq!(verify_stack(&expected, jpeg, raw), Ok(()));

    let mut fresh = expected.clone();
    let membership = fresh.assets[1]
        .immich_stack_membership
        .as_mut()
        .ok_or("stack membership missing")?;
    membership.id = "other-stack".into();
    assert_eq!(verify_stack(&fresh, jpeg, raw), Err(STACK.into()));

    let mut fresh = expected.clone();
    for asset in &mut fresh.assets {
        let membership = asset
            .immich_stack_membership
            .as_mut()
            .ok_or("stack membership missing")?;
        membership.asset_count = 3;
    }
    assert_eq!(verify_stack(&fresh, jpeg, raw), Err(STACK.into()));

    let mut fresh = expected.clone();
    fresh.assets[1].immich_visibility = Some(ImmichVisibility::Archive);
    assert_eq!(verify_stack(&fresh, jpeg, raw), Err(STACK.into()));

    let mut fresh = expected.clone();
    let duplicate_id = fresh.assets[0].key.asset_id.clone();
    fresh.assets[1].key.asset_id = duplicate_id;
    assert_eq!(verify_stack(&fresh, jpeg, raw), Err(STACK.into()));
    Ok(())
}

#[test]
fn immich_verification_binds_both_sha256_signatures_to_their_roles() {
    let expected = stack();
    let jpeg = &expected.files[0].signature;
    let raw = &expected.files[1].signature;

    for index in 0..expected.files.len() {
        let mut fresh = expected.clone();
        fresh.files[index].signature.sha256 = "c".repeat(64);
        assert_eq!(fresh.validate(), Ok(()));
        assert_eq!(verify_stack(&fresh, jpeg, raw), Err(STACK.into()));
    }

    let mut fresh = expected.clone();
    fresh.files[0].resource.role = ResourceRole::RawImage;
    fresh.files[1].resource.role = ResourceRole::Image;
    assert_eq!(fresh.validate(), Ok(()));
    assert_eq!(verify_stack(&fresh, jpeg, raw), Err(STALE.into()));
}

#[test]
fn apple_verification_rejects_export_drift() {
    let expected = inspection().source.asset;
    let bundle = TransferBundle {
        assets: vec![expected.clone()],
        files: vec![transfer_file(jpeg()), transfer_file(raw())],
    };
    assert_eq!(verify_apple(&bundle, &expected), Ok(()));

    let mut fresh = bundle.clone();
    fresh.assets[0].revision = "changed".into();
    assert_eq!(verify_apple(&fresh, &expected), Err(STALE.into()));

    let mut fresh = bundle.clone();
    fresh.assets[0].apple_visibility = AppleVisibility::Hidden;
    assert_eq!(verify_apple(&fresh, &expected), Err(STALE.into()));

    let mut fresh = bundle.clone();
    fresh.assets[0].captured_at = None;
    assert_eq!(verify_apple(&fresh, &expected), Err(STALE.into()));

    let mut fresh = bundle.clone();
    fresh.files[1].resource.role = ResourceRole::Image;
    assert_eq!(fresh.validate(), Ok(()));
    assert!(verify_apple(&fresh, &expected).is_err());

    let mut fresh = bundle;
    fresh.assets[0].resources[1].role = ResourceRole::Image;
    fresh.files[1].resource.role = ResourceRole::Image;
    assert_eq!(fresh.validate(), Ok(()));
    assert!(verify_apple(&fresh, &expected).is_err());
}
