//! Manual face associations on generated pixel fixtures; no recognition or personal data.
use super::*;
use suwop_core::{
    browser::BrowserOptions,
    query::{GalleryLayout, Grouping, People, PersonSummary},
    session::SessionSnapshot,
};
use suwop_repository::facets::FacetKind;

const VISIBLE: &str = "Generated visible person";
const HIDDEN: &str = "Generated hidden person";
const PROTECTED: &str = "Generated protected-only person";

struct Faces {
    visible: String,
    hidden: String,
    protected: String,
}

/// From the listing of a real server to the catalog and the list of people that is read from it.
pub(super) async fn exercise(
    ctx: &Context,
    session: &Session,
    ids: &[String],
) -> Result<(), String> {
    let first = ids.first().ok_or("missing generated fixture")?;
    let second = ids.get(1).ok_or("missing second generated fixture")?;
    let faces = attach(ctx, session, first, second).await?;
    let core = live_locked_core(session.clone());
    refresh(ctx, &core).await?;
    let mut everyone = names(&people(&core)?);
    everyone.sort();
    assert_eq!(everyone, [(PROTECTED.into(), 1), (VISIBLE.into(), 1)]);
    assert_eq!(found(&core, PROTECTED)?, 1);

    core.journal
        .catalog
        .write(|tx| tx.fixture_block(&key(session, second), true, true))
        .map_err(|e| e.to_string())?;
    refresh(ctx, &core).await?;
    let shown = people(&core)?;
    assert_eq!(names(&shown), [(VISIBLE.into(), 1)]);
    assert_eq!(shown[0].key.id, faces.visible);
    let cover = shown[0].cover.as_ref().map(|cover| &cover.key);
    assert_eq!(cover, Some(&key(session, first)));
    assert_eq!(found(&core, VISIBLE)?, 1);
    for (id, name) in [(&faces.hidden, HIDDEN), (&faces.protected, PROTECTED)] {
        assert_eq!(found(&core, name)?, 0);
        assert!(!stored(&core, session, id)?);
    }
    assert!(stored(&core, session, &faces.visible)?);
    Ok(())
}

fn key(session: &Session, id: &str) -> AssetKey {
    AssetKey {
        provider: Provider::Immich,
        scope: session.scope.clone(),
        asset_id: id.into(),
    }
}

fn everything() -> SessionSnapshot {
    SessionSnapshot {
        current: u64::MAX,
        full: u64::MAX,
        ready: true,
        apple_ok: true,
        ..SessionSnapshot::default()
    }
}

fn people(core: &LiveCore) -> Result<Vec<PersonSummary>, String> {
    let request = People {
        after: None,
        keys: vec![],
        limit: 100,
    };
    core.journal
        .catalog
        .read(|tx| request.read(tx, &everything(), 0))
        .map_err(|e| e.to_string())
}

fn names(people: &[PersonSummary]) -> Vec<(String, u32)> {
    people
        .iter()
        .map(|person| (person.name.clone(), person.count))
        .collect()
}

fn found(core: &LiveCore, text: &str) -> Result<u32, String> {
    let layout = GalleryLayout {
        spec: BrowserOptions {
            query: text.into(),
            ..BrowserOptions::default()
        },
        grouping: Grouping::All,
    };
    core.journal
        .catalog
        .read(|tx| layout.read(tx, &everything(), 0))
        .map(|layout| layout.total)
        .map_err(|e| e.to_string())
}

fn stored(core: &LiveCore, session: &Session, person: &str) -> Result<bool, String> {
    core.journal
        .catalog
        .read(|tx| tx.facet(FacetKind::Person, Some(&session.scope), person))
        .map(|facet| facet.is_some())
        .map_err(|e| e.to_string())
}

async fn refresh(ctx: &Context, core: &LiveCore) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs_f64();
    let mut effects = core.process_event(Event::Refresh {
        permission: false,
        now,
        time_zone: None,
    });
    let mut listings = 0;
    while let Some(Effect::Io(mut request)) = effects.pop() {
        let result = match &request.operation {
            ShellOperation::Http(http) => {
                let listing = http.url.ends_with("/search/metadata");
                if listing {
                    let body = http.body.as_ref().ok_or("missing listing query")?;
                    assert_eq!(body["withPeople"], true);
                    listings += 1;
                }
                suwop_core::app::io::<Value>(ctx, ShellOperation::Http(http.clone())).await
            }
            ShellOperation::AppleScanOpen { scope, .. } => serde_json::to_value(
                crate::common::full_snapshot(Provider::Apple, scope.clone(), now),
            )
            .map_err(|e| e.to_string()),
            _ => Err("unexpected people fixture operation".into()),
        };
        effects.extend(
            core.resolve(&mut request, live_response(result))
                .map_err(|_| "people effect resolve")?,
        );
    }
    assert!(listings > 0);
    core.view().error.map_or(Ok(()), Err)
}

async fn attach(
    ctx: &Context,
    session: &Session,
    first: &str,
    second: &str,
) -> Result<Faces, String> {
    let mut faces = vec![];
    for (name, is_hidden, asset) in [
        (VISIBLE, false, first),
        (HIDDEN, true, first),
        (PROTECTED, false, second),
    ] {
        let person: Value = session
            .json(
                ctx,
                "people",
                "POST",
                Some(json!({"name":name,"isHidden":is_hidden})),
            )
            .await?;
        let person = person["id"].as_str().ok_or("missing fixture person")?;
        let face = json!({"assetId":asset,"personId":person,"imageWidth":1,"imageHeight":1,"x":0,"y":0,"width":1,"height":1});
        let _: Value = session.json(ctx, "faces", "POST", Some(face)).await?;
        faces.push(person.to_owned());
    }
    // Earlier generated metadata writes enqueue EXIF and sidecar work.
    super::wait_metadata_queues(ctx, session).await?;
    let asset: Value = session
        .json(ctx, &format!("assets/{first}"), "GET", None)
        .await?;
    let attached = asset["people"].as_array().ok_or("missing people")?;
    for (id, is_hidden) in [(&faces[0], false), (&faces[1], true)] {
        assert!(
            attached
                .iter()
                .any(|person| person["id"] == **id && person["isHidden"] == is_hidden),
            "The server must tell about both people of the photo before the listing"
        );
    }
    let [visible, hidden, protected] = <[String; 3]>::try_from(faces).map_err(|_| "faces")?;
    Ok(Faces {
        visible,
        hidden,
        protected,
    })
}
