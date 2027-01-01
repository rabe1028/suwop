use super::photo_conditions::{Library, before_the_grant, both, photo, when};
use suwop_core::{
    domain::{AppleVisibility, Provider, StoredAsset},
    metadata::{AssetMetadata, AssetPerson},
    query::*,
    session::SessionSnapshot,
};
use suwop_repository::{ScopeId, Upsert, model::ImmichVisibility};

type Test = Result<(), Box<dyn std::error::Error>>;

fn with(people: &[(&str, &str)]) -> AssetMetadata {
    AssetMetadata {
        people: Some(
            people
                .iter()
                .map(|(id, name)| AssetPerson {
                    id: (*id).into(),
                    name: (*name).into(),
                })
                .collect(),
        ),
        ..Default::default()
    }
}

fn read(
    library: &Library,
    session: &SessionSnapshot,
    request: &People,
) -> Result<Vec<PersonSummary>, StoreError> {
    library.catalog.read(|tx| request.read(tx, session, 0))
}

fn everyone(limit: u32) -> People {
    People {
        after: None,
        keys: vec![],
        limit,
    }
}

fn named(people: &[PersonSummary]) -> Vec<(&str, u32)> {
    people
        .iter()
        .map(|person| (person.key.id.as_str(), person.count))
        .collect()
}

fn family() -> Result<Library, Box<dyn std::error::Error>> {
    let library = Library::new(&[
        photo("a1", 1.),
        photo("i1", 1.),
        photo("i2", 2.),
        photo("i3", 3.),
        photo("i4", 4.),
    ])?;
    library.say("i1", with(&[("child", "はな"), ("other", "三郎")]))?;
    library.say("i2", with(&[("child", "はな"), ("parent", "太郎")]))?;
    library.say("i3", with(&[("child", "はな"), ("other", "三郎")]))?;
    library.say("i4", with(&[("friend", "次郎"), ("other", "三郎")]))?;
    Ok(library)
}

#[test]
fn people_open_as_exactly_the_photos_that_they_count() -> Test {
    let library = family()?;
    for session in [both(), before_the_grant()] {
        let people = read(&library, &session, &everyone(100))?;
        assert_eq!(
            named(&people),
            [("child", 3), ("other", 3), ("parent", 1), ("friend", 1)]
        );
        for person in people {
            let spec = when(PhotoConditions {
                people: vec![person.key.clone()],
                ..Default::default()
            });
            let shown = library.shown(&session, &spec)?;
            assert_eq!(
                u32::try_from(shown.len())?,
                person.count,
                "{:?}",
                person.key
            );
            assert_eq!(
                shown.first(),
                person.cover.map(|cover| cover.key.asset_id).as_ref()
            );
        }
    }
    Ok(())
}

#[test]
fn pages_and_chosen_people_keep_the_order_of_the_list() -> Test {
    let library = family()?;
    let all = read(&library, &both(), &everyone(100))?;
    let mut paged = vec![];
    loop {
        let after = paged.last().map(|person: &PersonSummary| person.cursor);
        let page = read(
            &library,
            &both(),
            &People {
                after,
                ..everyone(1)
            },
        )?;
        if page.is_empty() {
            break;
        }
        paged.extend(page);
    }
    assert_eq!(named(&paged), named(&all));
    let unknown = PersonKey {
        scope: "immich".into(),
        id: "unknown".into(),
    };
    let choose = |keys| {
        read(
            &library,
            &both(),
            &People {
                keys,
                ..everyone(100)
            },
        )
    };
    let chosen = choose(vec![
        all[1].key.clone(),
        unknown.clone(),
        all[0].key.clone(),
    ])?;
    assert_eq!(named(&chosen), [("child", 3), ("other", 3)]);
    assert!(choose(vec![unknown])?.is_empty());
    Ok(())
}

#[test]
fn people_without_a_name_follow_everyone_who_has_one() -> Test {
    let library = family()?;
    for name in ["i1", "i2", "i3", "i4"] {
        let mut people = vec![("stranger", "")];
        if name == "i1" {
            people.extend([("child", "はな"), ("passer", " ")]);
        }
        library.say(name, with(&people))?;
    }
    let all = read(&library, &both(), &everyone(100))?;
    assert_eq!(named(&all), [("child", 1), ("stranger", 4), ("passer", 1)]);
    assert_eq!(all[1].name, "");
    assert_eq!(
        named(&read(&library, &both(), &everyone(1))?),
        [("child", 1)]
    );
    let rest = read(
        &library,
        &both(),
        &People {
            after: Some(all[0].cursor),
            ..everyone(100)
        },
    )?;
    assert_eq!(named(&rest), [("stranger", 4), ("passer", 1)]);
    let spec = when(PhotoConditions {
        people: vec![all[1].key.clone()],
        ..Default::default()
    });
    assert_eq!(library.shown(&both(), &spec)?.len(), 4);
    Ok(())
}

#[test]
fn people_of_apple_photos_wait_for_the_grant() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("i1", 1.), photo("a2", 2.)])?;
    library.say("a1", with(&[("apple", "太郎"), ("apple-unnamed", "")]))?;
    library.say("a2", with(&[("apple", "太郎")]))?;
    library.say("i1", with(&[("immich", "はな")]))?;
    let granted = read(&library, &both(), &everyone(100))?;
    assert_eq!(
        named(&granted),
        [("apple", 2), ("immich", 1), ("apple-unnamed", 1)]
    );
    assert!(granted.iter().all(|person| person.cover.is_some()));
    let waiting = read(&library, &before_the_grant(), &everyone(100))?;
    assert_eq!(named(&waiting), [("immich", 1)]);
    let cover = waiting[0].cover.as_ref().map(|cover| cover.key.provider);
    assert_eq!(cover, Some(Provider::Immich));
    let chosen = People {
        keys: granted.into_iter().map(|person| person.key).collect(),
        ..everyone(100)
    };
    assert_eq!(named(&read(&library, &both(), &chosen)?).len(), 3);
    assert_eq!(
        named(&read(&library, &before_the_grant(), &chosen)?),
        [("immich", 1)]
    );
    Ok(())
}

#[test]
fn a_person_only_on_photos_that_are_not_shown_is_not_listed() -> Test {
    let of_apple = |change: fn(&mut StoredAsset)| ("a2", change);
    let of_immich = |change: fn(&mut StoredAsset)| ("i2", change);
    for (name, change) in [
        of_apple(|asset| asset.apple_visibility = AppleVisibility::Hidden),
        of_immich(|asset| asset.immich_visibility = Some(ImmichVisibility::Locked)),
        of_immich(|asset| asset.immich_visibility = Some(ImmichVisibility::Archive)),
    ] {
        let library = with_a_secret(name)?;
        assert_eq!(
            named(&read(&library, &both(), &everyone(100))?),
            [("shown", 2), ("secret", 1), ("nobody", 1)]
        );
        let mut asset = photo(name, 2.);
        change(&mut asset);
        library.catalog.write(|tx| {
            let scope: ScopeId = tx.scope(asset.key.provider, &asset.key.scope)?;
            tx.upsert_assets(scope, &[asset], Upsert::Verified)
        })?;
        assert_eq!(
            named(&read(&library, &both(), &everyone(100))?),
            [("shown", 1)]
        );
    }
    let library = with_a_secret("i2")?;
    library
        .catalog
        .write(|tx| tx.fixture_block(&photo("i2", 2.).key, true, true))?;
    assert_eq!(
        named(&read(&library, &both(), &everyone(100))?),
        [("shown", 1)]
    );
    let chosen = People {
        keys: vec![PersonKey {
            scope: "immich".into(),
            id: "secret".into(),
        }],
        ..everyone(1)
    };
    assert!(read(&library, &both(), &chosen)?.is_empty());
    library
        .catalog
        .write(|tx| tx.fixture_block(&photo("i2", 2.).key, false, false))?;
    let back = read(&library, &both(), &chosen)?;
    assert_eq!(
        (named(&back), back[0].name.as_str()),
        (vec![("secret", 1)], "秘密")
    );
    assert!(back[0].cover.is_some());
    let disconnected = SessionSnapshot {
        current: 1,
        full: 1,
        ..both()
    };
    assert_eq!(
        named(&read(&library, &disconnected, &everyone(100))?),
        [("", 0); 0]
    );
    Ok(())
}

/// `shown` is also on a photo that everybody may see. The others are only on `name`.
fn with_a_secret(name: &str) -> Result<Library, Box<dyn std::error::Error>> {
    let other = if name.starts_with('a') { "a1" } else { "i1" };
    let library = Library::new(&[photo(other, 1.), photo(name, 2.)])?;
    library.say(other, with(&[("shown", "shown")]))?;
    library.say(
        name,
        with(&[("shown", "shown"), ("secret", "秘密"), ("nobody", "")]),
    )?;
    Ok(library)
}

#[test]
fn requests_for_people_are_bounded() -> Test {
    let library = family()?;
    for limit in [0, 101] {
        assert!(read(&library, &both(), &everyone(limit)).is_err());
    }
    let keys = (0..51)
        .map(|index| PersonKey {
            scope: "immich".into(),
            id: index.to_string(),
        })
        .collect();
    assert!(
        read(
            &library,
            &both(),
            &People {
                keys,
                ..everyone(1)
            }
        )
        .is_err()
    );
    Ok(())
}
