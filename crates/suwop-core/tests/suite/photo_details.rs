use super::{
    photo_conditions::{Library, before_the_grant, both, photo},
    queries::page,
};
use suwop_core::{
    browser::BrowserOptions,
    domain::{AppleVisibility, Provider},
    metadata::{AssetMetadata, AssetPerson},
    query::*,
    session::SessionSnapshot,
};
use suwop_repository::{ScopeId, Upsert, model::ImmichVisibility};

type Test = Result<(), Box<dyn std::error::Error>>;

fn captioned(text: &str) -> AssetMetadata {
    AssetMetadata {
        caption: Some(text.into()),
        ..Default::default()
    }
}

/// Of the only photo. A photo that loses a copy may continue under another id.
fn detail(
    library: &Library,
    session: &SessionSnapshot,
) -> Result<PhotoInfo, Box<dyn std::error::Error>> {
    let tiles = page(&library.catalog, session, BrowserOptions::default())?.tiles;
    let id = tiles.first().ok_or("no photo is shown")?.id;
    Ok(library
        .catalog
        .read(|tx| PhotoDetail { id }.read(tx, session, 0))?)
}

fn description(info: &PhotoInfo, provider: Provider) -> Option<&PhotoDescription> {
    let target = info
        .metadata_targets
        .iter()
        .find(|target| target.provider == provider)?;
    info.descriptions
        .iter()
        .find(|description| description.target == target.id)
}

fn copies(info: &PhotoInfo) -> Vec<&str> {
    info.copies
        .iter()
        .map(|copy| copy.key.asset_id.as_str())
        .collect()
}

#[test]
fn each_library_has_its_own_description_and_empty_is_not_unread() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("i1", 1.)])?;
    let info = detail(&library, &both())?;
    assert_eq!(copies(&info), ["a1", "i1"]);
    assert!(info.copies.iter().all(|copy| copy.metadata.is_none()));
    let immich = description(&info, Provider::Immich).ok_or("a target")?;
    assert_eq!(immich.issue, Some(DescriptionIssue::Unread));
    assert_eq!((&immich.caption, &immich.draft), (&None, &None));

    library.say("i1", captioned(""))?;
    let info = detail(&library, &both())?;
    let immich = description(&info, Provider::Immich).ok_or("a target")?;
    assert_eq!(immich.issue, None);
    assert_eq!(immich.caption.as_deref(), Some(""));
    assert_eq!(immich.draft.as_deref(), Some(""));
    let apple = description(&info, Provider::Apple).ok_or("a target")?;
    assert_eq!(apple.issue, Some(DescriptionIssue::Unread));
    assert_eq!(apple.caption, None);

    library.say("a1", captioned("写真アプリの説明"))?;
    library
        .catalog
        .write(|tx| tx.set_description(&photo("a1", 1.).key, Some("このアプリの説明")))?;
    let info = detail(&library, &both())?;
    let apple = description(&info, Provider::Apple).ok_or("a target")?;
    assert_eq!(apple.caption.as_deref(), Some("写真アプリの説明"));
    assert_eq!(apple.app_description.as_deref(), Some("このアプリの説明"));
    assert_eq!(apple.draft.as_deref(), Some("このアプリの説明"));
    let immich = description(&info, Provider::Immich).ok_or("a target")?;
    assert_eq!(immich.caption.as_deref(), Some(""));
    assert_eq!(immich.app_description, None);
    Ok(())
}

#[test]
fn a_caption_that_is_not_wholly_known_is_not_offered_for_editing() -> Test {
    let library = Library::new(&[photo("i1", 1.), photo("i01", 1.)])?;
    let read = || -> Result<PhotoDescription, Box<dyn std::error::Error>> {
        let info = detail(&library, &both())?;
        assert_eq!(copies(&info), ["i1", "i01"]);
        let [description] = info.descriptions.as_slice() else {
            return Err("one target".into());
        };
        Ok(description.clone())
    };
    library.say("i1", captioned("海"))?;
    assert_eq!(read()?.issue, Some(DescriptionIssue::Unread));
    library.say("i01", captioned("山"))?;
    let differs = read()?;
    assert_eq!(differs.issue, Some(DescriptionIssue::Varies));
    assert_eq!((differs.caption, differs.draft), (None, None));
    library.say("i01", captioned("海"))?;
    let same = read()?;
    assert_eq!((same.issue, same.draft.as_deref()), (None, Some("海")));

    for name in ["i1", "i01"] {
        library.say(name, captioned(&"海".repeat(10_000)))?;
    }
    let long = read()?;
    assert_eq!(long.issue, Some(DescriptionIssue::Truncated));
    assert!(long.caption.is_some_and(|text| text.starts_with('海')));
    assert_eq!(long.draft, None);
    Ok(())
}

#[test]
fn different_descriptions_of_the_app_are_all_visible_to_an_editor() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("a01", 1.)])?;
    library.catalog.write(|tx| {
        tx.set_description(&photo("a1", 1.).key, Some("海"))?;
        tx.set_description(&photo("a01", 1.).key, Some("山"))
    })?;
    let info = detail(&library, &both())?;
    let apple = description(&info, Provider::Apple).ok_or("a target")?;
    assert_eq!(apple.app_description.as_deref(), Some("海\n山"));
    assert_eq!(apple.draft, apple.app_description);
    Ok(())
}

#[test]
fn a_copy_tells_its_facts_and_the_shown_one_its_size() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("i1", 1.)])?;
    for (name, width) in [("a1", 40), ("i1", 80)] {
        library.say(
            name,
            AssetMetadata {
                width: Some(width),
                height: Some(30),
                people: Some(vec![AssetPerson {
                    id: name.into(),
                    name: format!("person {name}"),
                }]),
                city: Some(format!("city {name}")),
                ..Default::default()
            },
        )?;
    }
    let info = detail(&library, &both())?;
    let shown = library
        .catalog
        .read(|tx| {
            PhotoTiles {
                ids: vec![1],
                spec: None,
            }
            .read(tx, &both(), 0)
        })?
        .tiles
        .remove(0)
        .preview
        .key;
    let expected = if shown.provider == Provider::Apple {
        40
    } else {
        80
    };
    assert_eq!((info.width, info.height), (Some(expected), Some(30)));
    for copy in &info.copies {
        let name = &copy.key.asset_id;
        let people = copy.people.as_deref().unwrap_or_default();
        assert_eq!(people[0].name, format!("person {name}"));
        let place = copy.place.clone().unwrap_or_default();
        assert_eq!(place.city, Some(format!("city {name}")));
        assert_eq!((&copy.labels, copy.has_recognized_text), (&None, None));
    }
    Ok(())
}

#[test]
fn copies_that_may_not_be_shown_tell_nothing() -> Test {
    let library = || -> Result<Library, Box<dyn std::error::Error>> {
        let library = Library::new(&[photo("a1", 1.), photo("i1", 1.)])?;
        library.say("a1", captioned("apple secret"))?;
        library.say("i1", captioned("immich secret"))?;
        Ok(library)
    };
    let told = |library: &Library,
                session: &SessionSnapshot|
     -> Result<String, Box<dyn std::error::Error>> {
        Ok(serde_json::to_string(&detail(library, session)?)?)
    };

    let open = library()?;
    let all = told(&open, &both())?;
    assert!(all.contains("apple secret") && all.contains("immich secret"));
    let before = told(&open, &before_the_grant())?;
    assert!(before.contains("immich secret") && !before.contains("apple secret"));

    let protected = library()?;
    protected
        .catalog
        .write(|tx| tx.fixture_block(&photo("i1", 1.).key, true, true))?;
    let rest = told(&protected, &both())?;
    assert!(rest.contains("apple secret") && !rest.contains("immich secret"));

    let hidden = library()?;
    let mut apple = photo("a1", 1.);
    apple.apple_visibility = AppleVisibility::Hidden;
    let mut immich = photo("i1", 1.);
    immich.immich_visibility = Some(ImmichVisibility::Locked);
    hidden.catalog.write(|tx| {
        let scope: ScopeId = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &[apple], Upsert::Verified)
    })?;
    let rest = told(&hidden, &both())?;
    assert!(rest.contains("immich secret") && !rest.contains("apple secret"));
    hidden.catalog.write(|tx| {
        let scope: ScopeId = tx.scope(Provider::Immich, "immich")?;
        tx.upsert_assets(scope, &[immich], Upsert::Verified)
    })?;
    let locked = detail(&hidden, &both())?;
    assert!(locked.copies.is_empty() && locked.descriptions.is_empty());
    assert!(!told(&hidden, &both())?.contains("secret"));
    Ok(())
}
