use super::trash::native;
use serde_json::json;
use std::sync::atomic::Ordering::SeqCst;
use suwop_core::{
    app::{Model, Suwop},
    domain::{AssetKey, Provider},
    immich::Asset,
    trash::{TrashIdentity, TrashItem},
};
use suwop_repository::fences::FenceKind;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn deleted(visibility: Option<&str>) -> Test<(Model, AssetKey)> {
    let mut fields = native(true);
    fields["visibility"] = json!(visibility);
    let asset: Asset = serde_json::from_value(fields)?;
    let item = TrashItem {
        asset: asset.record("remote", None, None),
        identity: TrashIdentity::from_asset("remote", &asset)?,
    };
    let key = item.identity.key.clone();
    let model = Model {
        ready: true,
        ..Model::default()
    };
    model.catalog.write(|tx| {
        let scope = tx.scope(Provider::Immich, "remote")?;
        tx.append_trash(scope, &key.asset_id, &item)
    })?;
    model.access.set_verified_trash(Some("remote".into()));
    Ok((model, key))
}

fn is_shown(model: &Model, key: &AssetKey) -> Test<bool> {
    let (keys, _) =
        Suwop::trash_content_membership(model, std::slice::from_ref(key)).ok_or("no membership")?;
    Ok(keys.contains(key))
}

#[test]
fn a_photo_in_the_trash_is_shown_there_and_stays_outside_the_library() -> Test {
    let (model, key) = deleted(Some("timeline"))?;
    assert!(is_shown(&model, &key)?);
    let (library, _) = Suwop::ordinary_content_membership(&model, std::slice::from_ref(&key))
        .ok_or("no membership")?;
    assert_eq!(library, []);
    Ok(())
}

#[test]
fn archived_locked_and_unclassified_photos_in_the_trash_are_not_shown() -> Test {
    for visibility in [Some("archive"), Some("locked"), Some("hidden"), None] {
        let (model, key) = deleted(visibility)?;
        assert!(!is_shown(&model, &key)?, "{visibility:?}");
    }
    Ok(())
}

#[test]
fn protected_photos_in_the_trash_are_not_shown() -> Test {
    for kind in [
        FenceKind::AppProtected,
        FenceKind::LiveHeld,
        FenceKind::ImmichVisibility,
    ] {
        let (model, key) = deleted(Some("timeline"))?;
        model
            .catalog
            .write(|tx| tx.set_fences("private", kind, std::slice::from_ref(&key)))?;
        assert!(!is_shown(&model, &key)?, "{kind:?}");
    }
    Ok(())
}

#[test]
fn only_the_trash_that_was_listed_in_this_session_is_shown() -> Test {
    let (model, key) = deleted(Some("timeline"))?;
    for listed in [None, Some("another".to_owned())] {
        model.access.set_verified_trash(listed);
        assert!(!is_shown(&model, &key)?);
    }
    model.access.set_verified_trash(Some("remote".into()));
    assert!(is_shown(&model, &key)?);

    let (mut model, key) = deleted(Some("timeline"))?;
    model.ready = false;
    assert!(!is_shown(&model, &key)?);
    Ok(())
}

#[test]
fn photos_that_are_not_in_the_trash_of_immich_are_not_shown() -> Test {
    let (model, key) = deleted(Some("timeline"))?;
    let restored = AssetKey {
        asset_id: "restored".into(),
        ..key.clone()
    };
    let apple = AssetKey {
        provider: Provider::Apple,
        ..key
    };
    assert!(!is_shown(&model, &restored)?);
    assert!(!is_shown(&model, &apple)?);
    Ok(())
}

#[test]
fn a_change_of_access_makes_earlier_reads_of_the_trash_stale() -> Test {
    let (model, key) = deleted(Some("timeline"))?;
    let revision =
        || Suwop::trash_content_membership(&model, std::slice::from_ref(&key)).map(|(_, r)| r);
    let before = revision().ok_or("no membership")?;
    assert_eq!(revision().as_ref(), Some(&before));
    model.ordinary_generation.fetch_add(1, SeqCst);
    assert_ne!(revision().ok_or("no membership")?, before);
    Ok(())
}
