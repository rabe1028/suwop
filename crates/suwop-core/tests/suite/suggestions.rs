use super::photo_conditions::{Library, before_the_grant, both, photo, when};
use suwop_core::{
    albums::AlbumPermissions,
    browser::BrowserOptions,
    domain::{AppleVisibility, Presence, Provider, ResourceRole, ScanAccess},
    metadata::{AssetMetadata, AssetPerson, MediaKind},
    query::*,
    session::SessionSnapshot,
};
use suwop_repository::{Upsert, insight::*, model::ImmichVisibility};

type Test = Result<(), Box<dyn std::error::Error>>;

const AXES: [SuggestionAxis; 7] = [
    SuggestionAxis::Person,
    SuggestionAxis::Place,
    SuggestionAxis::Keyword,
    SuggestionAxis::Album,
    SuggestionAxis::Kind,
    SuggestionAxis::Label,
    SuggestionAxis::Year,
];

struct Said<'a> {
    people: &'a [(&'a str, &'a str)],
    words: &'a [&'a str],
    city: &'a str,
    kinds: &'a [MediaKind],
    labels: &'a [SceneLabel],
}

impl Library {
    fn describe(&self, name: &str, said: &Said<'_>) -> Test {
        let people = said.people.iter().map(|(id, name)| AssetPerson {
            id: (*id).into(),
            name: (*name).into(),
        });
        self.say(
            name,
            AssetMetadata {
                people: Some(people.collect()),
                keywords: Some(said.words.iter().map(|word| (*word).into()).collect()),
                city: Some(said.city.into()),
                kinds: said.kinds.to_vec(),
                ..Default::default()
            },
        )?;
        let asset = photo(name, 0.);
        let labels = InsightResult {
            key: asset.key,
            revision: asset.revision,
            outcome: InsightOutcome::Scene {
                labels: said.labels.to_vec(),
                words: vec![],
            },
        };
        self.catalog
            .write(|tx| tx.submit_insights(1, vec![labels]))?;
        Ok(())
    }

    fn albums(&self, provider: Provider, albums: &[(&str, &[&str])]) -> Test {
        let name = if provider == Provider::Apple {
            "apple"
        } else {
            "immich"
        };
        self.catalog.write(|tx| {
            let scope = tx.scope(provider, name)?;
            tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())?;
            for (place, (title, members)) in (0..).zip(albums) {
                let own = AlbumPermissions::default();
                let album = tx.put_album(scope, title, place, title, &own)?;
                let members = members.iter().map(|name| (*name).into());
                tx.put_members(album, 0, &members.collect::<Vec<_>>())?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn suggest(
        &self,
        session: &SessionSnapshot,
        spec: &BrowserOptions,
        axis: SuggestionAxis,
        word: &str,
    ) -> Result<Vec<SearchSuggestion>, StoreError> {
        let search = SuggestionSearch {
            word: word.into(),
            spec: spec.clone(),
            axes: vec![axis],
            limit: 20,
        };
        let reply = self.catalog.read(|tx| search.read(tx, session, 0))?;
        assert!(reply.suggestions.iter().all(|found| found.axis == axis));
        Ok(reply.suggestions)
    }

    fn texts(
        &self,
        session: &SessionSnapshot,
        spec: &BrowserOptions,
        axis: SuggestionAxis,
        word: &str,
    ) -> Result<Vec<String>, StoreError> {
        let found = self.suggest(session, spec, axis, word)?;
        Ok(found.into_iter().map(|found| found.text).collect())
    }

    /// Chooses every suggestion, and then every one that is left beside it.
    fn check_counts(
        &self,
        session: &SessionSnapshot,
        spec: &BrowserOptions,
        axis: SuggestionAxis,
        steps: usize,
    ) -> Result<usize, Box<dyn std::error::Error>> {
        let mut checked = 0;
        for found in self.suggest(session, spec, axis, "")? {
            let (alone, beside) = chosen(spec, &found);
            let shown = self.shown(session, &alone)?;
            assert_eq!(found.count as usize, shown.len(), "{found:?} {spec:?}");
            assert_ne!(found.count, 0, "{found:?}");
            let left = self.texts(session, &beside, axis, "")?;
            assert!(!left.contains(&found.text), "{found:?} is chosen");
            checked += 1;
            if steps > 1 {
                checked += self.check_counts(session, &beside, axis, steps - 1)?;
            }
        }
        Ok(checked)
    }
}

/// The search that a count is about, and the one that goes on after the choice. They differ
/// for kinds and labels, which are counted alone but chosen beside each other.
fn chosen(spec: &BrowserOptions, found: &SearchSuggestion) -> (BrowserOptions, BrowserOptions) {
    let (mut alone, mut beside) = (spec.clone(), spec.clone());
    for (spec, starts_over) in [(&mut alone, true), (&mut beside, false)] {
        let conditions = spec.conditions.get_or_insert_default();
        match found.axis {
            SuggestionAxis::Person => conditions.people.extend(found.person.clone()),
            SuggestionAxis::Keyword => conditions.keywords.push(found.text.clone()),
            SuggestionAxis::Kind => {
                if starts_over {
                    if conditions.kinds.contains(&MediaKind::Screenshots) {
                        conditions.hide_screenshots = None;
                    }
                    conditions.kinds.clear();
                }
                conditions.kinds.extend(found.kind);
            }
            SuggestionAxis::Label => {
                if starts_over {
                    conditions.labels.clear();
                }
                conditions.labels.extend(found.label);
            }
            SuggestionAxis::Album => spec.source = found.album.clone().map(WindowSource::Album),
            SuggestionAxis::Place | SuggestionAxis::Year => {
                spec.query = format!("{} {}", spec.query, found.text);
            }
        }
    }
    (alone, beside)
}

fn family() -> Result<Library, Box<dyn std::error::Error>> {
    use MediaKind::{Hdr, Panoramas, Screenshots};
    use SceneLabel::{Documents, Receipts};
    let mut video = photo("i4", 800.);
    video.resources[0].role = ResourceRole::Video;
    let library = Library::new(&[
        photo("a1", 1.),
        photo("i1", 1.),
        photo("a2", 2.),
        photo("i3", 400.),
        video,
        photo("i5", 5.),
    ])?;
    let hanako = ("hana", "花子");
    let taro = ("taro", "太郎");
    let said = Said {
        people: &[hanako],
        words: &["旅行"],
        city: "札幌市",
        kinds: &[Screenshots],
        labels: &[Receipts],
    };
    library.describe("a1", &said)?;
    library.describe(
        "i1",
        &Said {
            people: &[taro],
            words: &["旅行/海", "家族"],
            city: "小樽市",
            kinds: &[Hdr],
            ..said
        },
    )?;
    library.describe(
        "a2",
        &Said {
            people: &[hanako, ("nobody", " ")],
            words: &["家族", "旅行"],
            city: "鎌倉市",
            kinds: &[],
            labels: &[Documents, Receipts],
        },
    )?;
    library.describe(
        "i3",
        &Said {
            people: &[taro, ("mei", "めい"), ("unnamed", "")],
            words: &["旅行/海"],
            city: "札幌市",
            kinds: &[Panoramas, Screenshots],
            labels: &[],
        },
    )?;
    library.describe(
        "i4",
        &Said {
            people: &[("mei", "めい")],
            words: &["家族"],
            city: "札幌市",
            kinds: &[Hdr],
            labels: &[Documents],
        },
    )?;
    library.albums(Provider::Apple, &[("夏の旅", &["a1", "a2"])])?;
    library.albums(
        Provider::Immich,
        &[("家族", &["i1", "i4", "i5"]), ("空", &[])],
    )?;
    Ok(library)
}

#[test]
fn each_count_is_what_choosing_the_value_shows() -> Test {
    let library = family()?;
    let tidy = PhotoConditions {
        hide_screenshots: Some(true),
        ..Default::default()
    };
    let specs = [
        BrowserOptions::default(),
        BrowserOptions {
            query: "旅行".into(),
            ..Default::default()
        },
        BrowserOptions {
            presence: Some(Presence::ImmichOnly),
            ..Default::default()
        },
        when(tidy),
    ];
    for axis in AXES {
        for session in [both(), before_the_grant()] {
            for (index, spec) in specs.iter().enumerate() {
                let checked = library.check_counts(&session, spec, axis, 3)?;
                let first = library.suggest(&session, spec, axis, "")?.len();
                let one_value = matches!(axis, SuggestionAxis::Album | SuggestionAxis::Year);
                let second_value = index == 0 && session.apple_ok && !one_value;
                assert!(checked >= first + usize::from(second_value), "{axis:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_word_finds_values_in_either_kana_and_prefers_their_beginning() -> Test {
    use SuggestionAxis::{Album, Keyword, Kind, Label, Person, Place, Year};
    let library = family()?;
    library.describe(
        "i5",
        &Said {
            people: &[],
            words: &["夏の旅行"],
            city: "Sapporo Odori",
            kinds: &[],
            labels: &[],
        },
    )?;
    for (axis, word, expected) in [
        (Keyword, "旅行", vec!["旅行", "旅行/海", "夏の旅行"]),
        (Keyword, " 海 ", vec!["旅行/海"]),
        (Person, "メイ", vec!["めい"]),
        (Person, "花", vec!["花子"]),
        (Person, "", vec!["めい", "太郎", "花子"]),
        (Place, "市", vec!["札幌市", "小樽市", "鎌倉市"]),
        (Place, "ＯＤＯ", vec!["Sapporo Odori"]),
        (Album, "家", vec!["家族"]),
        (Album, "旅", vec!["夏の旅"]),
        (Album, "空", vec![]),
        (Kind, "スク", vec!["スクリーンショット"]),
        (Kind, "ﾊﾟﾉ", vec!["パノラマ"]),
        (Kind, "動", vec!["ビデオ"]),
        (Kind, "セルフィー", vec![]),
        (Label, "領収", vec!["レシート"]),
        (Label, "手書き", vec![]),
        (Year, "2022", vec!["2022年"]),
        (Year, "２０", vec!["2023年", "2022年", "2021年"]),
        (Keyword, "%", vec![]),
    ] {
        let found = library.texts(&both(), &BrowserOptions::default(), axis, word)?;
        assert_eq!(found, expected, "{axis:?} {word}");
    }
    Ok(())
}

#[test]
fn what_only_apple_says_waits_for_the_grant() -> Test {
    let library = family()?;
    let everything = BrowserOptions::default();
    let closed = before_the_grant();
    for (axis, hidden) in [
        (SuggestionAxis::Person, "花子"),
        (SuggestionAxis::Place, "鎌倉市"),
        (SuggestionAxis::Keyword, "旅行"),
        (SuggestionAxis::Album, "夏の旅"),
        (SuggestionAxis::Label, "レシート"),
    ] {
        let open = library.texts(&both(), &everything, axis, "")?;
        assert!(open.iter().any(|text| text == hidden), "{hidden}");
    }
    assert_eq!(
        library.texts(&closed, &everything, SuggestionAxis::Person, "")?,
        ["めい", "太郎"]
    );
    for (axis, hidden) in [
        (SuggestionAxis::Person, "花"),
        (SuggestionAxis::Place, "鎌倉"),
        (SuggestionAxis::Album, "夏"),
    ] {
        assert_eq!(library.texts(&closed, &everything, axis, hidden)?, [""; 0]);
    }
    library.catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        let scan = tx.begin_scan(scope)?;
        tx.scan_batch(scan, &[photo("a1", 1.)], &[])
    })?;
    for axis in AXES {
        library.check_counts(&closed, &everything, axis, 2)?;
    }
    let seen = library.suggest(&closed, &everything, SuggestionAxis::Person, "花")?;
    assert_eq!(seen.iter().map(|p| p.count).collect::<Vec<_>>(), [1]);
    let unseen = library.texts(&closed, &everything, SuggestionAxis::Place, "鎌倉")?;
    assert_eq!(unseen, [""; 0]);
    Ok(())
}

#[test]
fn photos_that_may_not_be_shown_suggest_nothing() -> Test {
    let secret = Said {
        people: &[("s", "秘密の人")],
        words: &["秘密"],
        city: "秘密市",
        kinds: &[MediaKind::Panoramas],
        labels: &[SceneLabel::Handwriting],
    };
    let library = Library::new(&[
        photo("a1", 1.),
        photo("i2", 800.),
        photo("i3", 800.),
        photo("i4", 4.),
    ])?;
    for name in ["a1", "i2", "i3"] {
        library.describe(name, &secret)?;
    }
    library.albums(Provider::Immich, &[("秘密の旅", &["i2", "i3"])])?;
    let count = |axis| -> Result<usize, StoreError> {
        let found = library.suggest(&both(), &BrowserOptions::default(), axis, "")?;
        Ok(found.len())
    };
    for axis in AXES {
        assert_ne!(count(axis)?, 0, "{axis:?}");
    }
    let mut hidden = photo("a1", 1.);
    hidden.apple_visibility = AppleVisibility::Hidden;
    let mut locked = photo("i3", 800.);
    locked.immich_visibility = Some(ImmichVisibility::Locked);
    library.catalog.write(|tx| {
        tx.fixture_block(&photo("i2", 800.).key, true, true)?;
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &[hidden], Upsert::Verified)?;
        let scope = tx.scope(Provider::Immich, "immich")?;
        tx.upsert_assets(scope, &[locked], Upsert::Verified)
    })?;
    for axis in [
        SuggestionAxis::Person,
        SuggestionAxis::Place,
        SuggestionAxis::Keyword,
        SuggestionAxis::Label,
    ] {
        assert_eq!(count(axis)?, 0, "{axis:?}");
    }
    let kinds = library.texts(
        &both(),
        &BrowserOptions::default(),
        SuggestionAxis::Kind,
        "",
    )?;
    assert_eq!(kinds, ["写真"]);
    Ok(())
}

#[test]
fn a_place_is_only_suggested_if_its_name_finds_it() -> Test {
    let mut video = photo("i4", 4.);
    video.resources[0].role = ResourceRole::Video;
    let library = Library::new(&[photo("i1", 1.), photo("i2", 2.), photo("i3", 3.), video])?;
    for (name, city) in [("i1", "動画"), ("i2", "昨日"), ("i3", "冬"), ("i4", "写真")] {
        library.say(
            name,
            AssetMetadata {
                city: Some(city.into()),
                ..Default::default()
            },
        )?;
    }
    let day = |query: &str| BrowserOptions {
        query: query.into(),
        reference_day: Some(20_231_115),
        ..Default::default()
    };
    let places = |spec: &BrowserOptions| library.texts(&both(), spec, SuggestionAxis::Place, "");
    assert_eq!(places(&day(""))?, ["写真", "冬"]);
    assert_eq!(places(&day("jpg"))?, ["冬"]);
    library.check_counts(&both(), &day(""), SuggestionAxis::Place, 2)?;
    let summer = Library::new(&[photo("i1", 1.), photo("i2", 140.)])?;
    summer.say(
        "i1",
        AssetMetadata {
            city: Some("夏".into()),
            ..Default::default()
        },
    )?;
    let found = summer.suggest(&both(), &day(""), SuggestionAxis::Place, "")?;
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].text.as_str(), found[0].count), ("夏", 2));
    assert_eq!(summer.shown(&both(), &day("夏"))?, ["i1", "i2"]);
    Ok(())
}

#[test]
fn a_person_without_a_name_is_never_suggested() -> Test {
    let library = family()?;
    for word in ["", " ", "nobody", "unnamed"] {
        let found = library.suggest(
            &both(),
            &BrowserOptions::default(),
            SuggestionAxis::Person,
            word,
        )?;
        assert!(found.iter().all(|person| !person.text.is_empty()));
        assert_eq!(found.len(), if word.trim().is_empty() { 3 } else { 0 });
    }
    let chosen = when(PhotoConditions {
        people: vec![PersonKey {
            scope: "immich".into(),
            id: "unnamed".into(),
        }],
        ..Default::default()
    });
    assert_eq!(library.shown(&both(), &chosen)?, ["i3"]);
    Ok(())
}

#[test]
fn a_request_is_bounded_and_answers_every_axis_in_turn() -> Test {
    let library = family()?;
    let read = |axes: &[SuggestionAxis], limit, query: &str| {
        let search = SuggestionSearch {
            word: String::new(),
            spec: BrowserOptions {
                query: query.into(),
                ..Default::default()
            },
            axes: axes.to_vec(),
            limit,
        };
        library.catalog.read(|tx| search.read(tx, &both(), 0))
    };
    let all = read(&[], 1, "")?.suggestions;
    assert!(all.iter().map(|found| found.axis).eq(AXES));
    let people = read(&[SuggestionAxis::Person], 2, "")?.suggestions;
    assert_eq!(people.len(), 2);
    for limit in [0, 21] {
        assert!(read(&[], limit, "").is_err());
    }
    assert!(read(&[SuggestionAxis::Person; 8], 1, "").is_err());
    let full = "jpg ".repeat(64);
    let left = read(&[SuggestionAxis::Year], 20, &full)?.suggestions;
    assert_eq!(left, []);
    Ok(())
}
