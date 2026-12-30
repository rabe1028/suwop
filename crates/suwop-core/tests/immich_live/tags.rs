//! A refresh against a real server learns the tags of a photo, and forgets a removed one.
use super::{Context, Event, Session, Value, json, wait_metadata_queues};
use suwop_core::{
    app::Model,
    browser::BrowserOptions,
    query::{GalleryLayout, Grouping},
    session::SessionSnapshot,
};

const TAG: &str = "旅行/海";

pub(super) async fn exercise(
    ctx: &Context,
    session: &Session,
    [tagged, plain]: [&str; 2],
) -> Result<(), String> {
    let created: Value = session
        .json(ctx, "tags", "PUT", Some(json!({"tags":[TAG]})))
        .await?;
    assert_eq!(created[0]["value"], TAG);
    let id = created[0]["id"].as_str().ok_or("missing tag")?;
    let members = format!("tags/{id}/assets");
    let ids = Some(json!({"ids":[tagged]}));
    let _: Value = session.json(ctx, &members, "PUT", ids.clone()).await?;
    let library = Library::new(session)?;
    let known = library.refresh(ctx, session, [tagged, plain]).await?;
    if session.version.description() == "2.7.5" {
        assert_eq!(known, [None, None]);
        assert_eq!(library.found("旅行")?, 0);
    } else {
        assert_eq!(known, [Some(vec![TAG.into()]), Some(vec![])]);
        assert_eq!(library.found("旅行")?, 1);
    }
    let _: Value = session.json(ctx, &members, "DELETE", ids).await?;
    let known = library.refresh(ctx, session, [tagged, plain]).await?;
    assert!(known.into_iter().flatten().all(|words| words.is_empty()));
    assert_eq!(library.found("旅行")?, 0);
    Ok(())
}

struct Library(Model);

impl Library {
    fn new(session: &Session) -> Result<Self, String> {
        let catalog = suwop_repository::fixture::CatalogFixture::new()
            .build()
            .map_err(|e| e.to_string())?;
        let mut model = Model::with_catalog(catalog);
        model.ready = true;
        model.session = Some(session.clone());
        Ok(Self(model))
    }

    async fn refresh(
        &self,
        ctx: &Context,
        session: &Session,
        ids: [&str; 2],
    ) -> Result<[Option<Vec<String>>; 2], String> {
        // A tag starts a sidecar job, and a photo that it changes during the scan stays unread.
        wait_metadata_queues(ctx, session).await?;
        let event = Event::Refresh {
            permission: false,
            now: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_secs_f64(),
            time_zone: None,
        };
        let done = suwop_core::workflow::run(ctx, event, &self.0).await;
        if let Some(error) = done.error {
            return Err(error);
        }
        let known = self
            .0
            .catalog
            .read(super::common::listed_facts)
            .map_err(|e| e.to_string())?;
        let words = |id: &str| {
            let facts = known.get(id).ok_or("the photo is not listed")?;
            Ok::<_, String>(facts.keywords.clone())
        };
        Ok([words(ids[0])?, words(ids[1])?])
    }

    fn found(&self, word: &str) -> Result<u32, String> {
        let spec = BrowserOptions {
            query: word.into(),
            ..Default::default()
        };
        let grouping = Grouping::All;
        let layout = GalleryLayout { spec, grouping };
        let session = SessionSnapshot::from_model(&self.0);
        let page = self.0.catalog.read(|tx| layout.read(tx, &session, 0));
        Ok(page.map_err(|e| e.to_string())?.total)
    }
}
