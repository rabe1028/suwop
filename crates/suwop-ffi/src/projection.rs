//! Select a fresh, small authority projection without constructing the gallery.
use crux_core::{App, Command};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use suwop_core::{
    app::{Event, Model, ShellView, Suwop},
    domain::AssetKey,
    immich_live_writes::{PairImagePhase, PairImageTicket, ordinary_live_image_ticket_issued},
};

pub enum Selection {
    Publish,
    Locked(suwop_core::immich_locked::LockedPageRequest),
    Ordinary(Vec<AssetKey>),
    Trash(Vec<AssetKey>),
    /// Exact private paired raster ticket. Answers only issued/not issued.
    PairImage(Box<PairImageTicket>, PairImagePhase),
    Progress,
}
pub type Query = Arc<Mutex<Option<Selection>>>;
pub struct ProjectionApp {
    reader: Option<crate::query::Reader>,
    query: Query,
    view_version: AtomicU64,
}
impl ProjectionApp {
    pub fn with_reader(mut self, reader: Option<crate::query::Reader>) -> Self {
        self.reader = reader;
        self
    }
    pub fn new(query: Query) -> Self {
        Self {
            query,
            reader: None,
            view_version: AtomicU64::new(0),
        }
    }
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Projection {
    Unavailable,
    Locked(Option<suwop_core::immich_locked::LockedPage>),
    Progress {
        version: String,
        progress: Option<String>,
    },
    Library(Box<ShellView>),
    Ordinary {
        keys: Vec<AssetKey>,
        revision: String,
    },
    PairImage {
        issued: bool,
    },
}
impl App for ProjectionApp {
    type Event = Event;
    type Model = Model;
    type Effect = <Suwop as App>::Effect;
    type ViewModel = Projection;
    fn update(&self, event: Event, model: &mut Model) -> Command<Self::Effect, Event> {
        if matches!(event, Event::FetchProgress { .. }) {
            return Suwop.update(event, model);
        }
        self.view_version.fetch_add(1, Ordering::SeqCst);
        Suwop.update(event, model)
    }
    fn view(&self, model: &Model) -> Projection {
        let Ok(query) = self.query.lock() else {
            // A poisoned selector grants no authority and cannot decode as a library.
            return Projection::Unavailable;
        };
        match query.as_ref() {
            Some(Selection::Locked(request)) => {
                Projection::Locked(suwop_core::immich_locked::page(model, request))
            }
            Some(Selection::Publish) => {
                if let Some(reader) = &self.reader {
                    reader.publish(model);
                }
                Projection::Unavailable
            }
            Some(Selection::Progress) => Projection::Progress {
                // Async revocation can happen without a model event.
                version: format!(
                    "{}:{}:{}:{}:{}:{}",
                    self.view_version.load(Ordering::SeqCst),
                    model.ordinary_generation.load(Ordering::SeqCst),
                    model.apple_generation.load(Ordering::SeqCst),
                    model.protection.generation.load(Ordering::SeqCst),
                    model.immich_locked.generation.load(Ordering::SeqCst),
                    model.immich_durable.archive.generation()
                ),
                progress: model.fetch_status.clone(),
            },
            Some(Selection::Ordinary(keys)) => {
                let Some((keys, revision)) = Suwop::ordinary_content_membership(model, keys) else {
                    return Projection::Unavailable;
                };
                Projection::Ordinary { keys, revision }
            }
            Some(Selection::Trash(keys)) => {
                let Some((keys, revision)) = Suwop::trash_content_membership(model, keys) else {
                    return Projection::Unavailable;
                };
                Projection::Ordinary { keys, revision }
            }
            Some(Selection::PairImage(ticket, phase)) => Projection::PairImage {
                issued: ordinary_live_image_ticket_issued(model, ticket, *phase),
            },
            None => Projection::Library(Box::new(Suwop::shell_view(model))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use suwop_core::domain::{
        AppleVisibility, ImmichStackState, LibrarySnapshot, Provider, ScanAccess, StoredAsset,
    };

    #[test]
    fn progress_does_not_invalidate_catalog_but_catalog_events_do() -> Result<(), String> {
        let app = ProjectionApp::new(Arc::new(Mutex::new(Some(Selection::Progress))));
        let mut model = Model::default();
        let _ = app.update(
            Event::FetchProgress {
                status: "8 / 19".into(),
            },
            &mut model,
        );
        let Projection::Progress { version, progress } = app.view(&model) else {
            return Err("progress missing".into());
        };
        assert_eq!(version, "0:0:0:0:0:0");
        assert_eq!(progress.as_deref(), Some("8 / 19"));
        let _ = app.update(Event::AppleChanged, &mut model);
        let Projection::Progress { version, .. } = app.view(&model) else {
            return Err("progress missing".into());
        };
        assert!(version.starts_with("1:"));
        model.ordinary_generation.fetch_add(1, Ordering::SeqCst);
        let Projection::Progress {
            version: revoked, ..
        } = app.view(&model)
        else {
            return Err("progress missing".into());
        };
        assert_ne!(version, revoked);
        Ok(())
    }

    #[test]
    fn membership_observes_async_revocation_and_every_model_update() -> Result<(), String> {
        let key = AssetKey {
            provider: Provider::Apple,
            scope: "apple".into(),
            asset_id: "photo".into(),
        };
        let asset = StoredAsset {
            key: key.clone(),
            name: "photo.jpg".into(),
            revision: "1".into(),
            apple_visibility: AppleVisibility::Visible,
            immich_parent_revision: None,
            immich_visibility: None,
            immich_stack: ImmichStackState::Unknown,
            immich_stack_membership: None,
            captured_at: None,
            modified_at: None,
            resources: vec![],
            is_favorite: false,
            latitude: None,
            longitude: None,
            inventory_complete: false,
            is_offline: false,
            deletion_blockers: vec![],
        };
        let mut model = Model::default();
        let mut snapshot = LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: vec![asset],
            access: ScanAccess::Full,
            scanned_at: None,
        };
        model.ready = true;
        model.access.grant(&snapshot);
        model
            .catalog
            .write(|tx| {
                let scope = tx.scope(Provider::Apple, "apple")?;
                let scan = tx.begin_scan(scope)?;
                tx.scan_batch(scan, &snapshot.assets, &[])?;
                tx.set_apple_gate(true)?;
                Ok(())
            })
            .map_err(|_| "scan")?;
        let app = ProjectionApp::new(Arc::new(Mutex::new(Some(Selection::Ordinary(vec![
            key.clone(),
        ])))));
        let Projection::Ordinary { keys, revision } = app.view(&model) else {
            return Err("missing authority".into());
        };
        assert_eq!(keys, vec![key]);
        // Repeated reads use the same authority, never a clock-sensitive private view.
        let Projection::Ordinary {
            revision: repeated, ..
        } = app.view(&model)
        else {
            return Err("missing authority".into());
        };
        assert_eq!(revision, repeated);
        model.ordinary_generation.fetch_add(1, Ordering::SeqCst);
        let Projection::Ordinary {
            revision: revoked, ..
        } = app.view(&model)
        else {
            return Err("missing authority".into());
        };
        assert_ne!(revision, revoked);
        snapshot.access = ScanAccess::Unavailable;
        model.access.grant(&snapshot);
        let before_update = model.ordinary_generation.load(Ordering::SeqCst);
        let _ = app.update(
            Event::Browse {
                options: suwop_core::browser::BrowserOptions::default(),
            },
            &mut model,
        );
        assert_eq!(
            model.ordinary_generation.load(Ordering::SeqCst),
            before_update
        );
        let Projection::Ordinary { keys, .. } = app.view(&model) else {
            return Err("missing authority".into());
        };
        assert_eq!(keys, [] as [suwop_core::domain::AssetKey; 0]);
        Ok(())
    }

    #[test]
    fn pair_image_query_answers_only_issued_and_rejects_unissued_ticket() -> Result<(), String> {
        let ticket: PairImageTicket = serde_json::from_value(serde_json::json!({
            "ownerID": "never-issued:1",
            "requestID": "00000001-0000-4000-8000-000000000000",
            "sceneID": "00000002-0000-4000-8000-000000000000",
            "presentation": {
                "parentKey": {"provider": "immich", "scope": "s", "assetID": "a"},
                "motionKey": {"provider": "immich", "scope": "s", "assetID": "b"},
                "proofID": "p",
                "generation": 1,
                "parentVisibility": "timeline",
                "motionVisibility": "hidden"
            },
            "kind": "thumbnail",
            "expectedRevision": "r",
            "request": {"url": "https://fixture.invalid/api", "method": "GET", "headers": {},
                "body": null, "fields": {}, "files": [], "downloadPath": null}
        }))
        .map_err(|e| e.to_string())?;
        let app = ProjectionApp::new(Arc::new(Mutex::new(Some(Selection::PairImage(
            Box::new(ticket),
            PairImagePhase::Read,
        )))));
        let encoded =
            serde_json::to_value(app.view(&Model::default())).map_err(|e| e.to_string())?;
        assert_eq!(encoded, serde_json::json!({"issued": false}));
        Ok(())
    }
}
