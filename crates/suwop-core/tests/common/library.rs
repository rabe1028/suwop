use crux_core::App;
use serde_json::Value;
use std::sync::Arc;
use suwop_core::{
    app::{Effect, Event, Model, ShellOperation, ShellResponse, Suwop},
    query::{Catalog, StoreError, TilePage},
    session::SessionSnapshot,
};

pub(super) struct TestLibrary {
    pub catalog: Arc<Catalog>,
    pub model: Model,
}
impl TestLibrary {
    pub fn new() -> Result<Self, StoreError> {
        Catalog::open_temp().map(Self::with_catalog)
    }
    pub fn open(root: &std::path::Path) -> Result<Self, StoreError> {
        Catalog::open(root).map(Self::with_catalog)
    }
    fn with_catalog(catalog: Arc<Catalog>) -> Self {
        let mut model = Model::with_catalog(catalog.clone());
        model.ready = true;
        model.state.schema_version = suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION;
        model.state.apple_scope = "apple".into();
        Self { catalog, model }
    }
    pub fn gallery(&self) -> Result<TilePage, StoreError> {
        super::queries::page(
            &self.catalog,
            &SessionSnapshot::from_model(&self.model),
            suwop_core::browser::BrowserOptions::default(),
        )
    }
    pub fn refresh(
        &mut self,
        mut shell: impl FnMut(ShellOperation) -> Result<Value, String>,
    ) -> Result<(), String> {
        self.refresh_observed(|op, _| shell(op))
    }
    pub fn refresh_observed(
        &mut self,
        mut shell: impl FnMut(ShellOperation, &Model) -> Result<Value, String>,
    ) -> Result<(), String> {
        let mut command = Suwop.update(
            Event::Refresh {
                permission: false,
                now: 10.,
            },
            &mut self.model,
        );
        for _ in 0..100 {
            for event in command.events() {
                assert!(Suwop.update(event, &mut self.model).is_done());
            }
            if command.is_done() {
                assert!(!self.model.busy);
                return self.model.error.clone().map_or(Ok(()), Err);
            }
            for Effect::Io(mut request) in command.effects().collect::<Vec<_>>() {
                let value = shell(request.operation.clone(), &self.model)?;
                request
                    .resolve(ShellResponse {
                        value: Some(value),
                        error: None,
                    })
                    .map_err(|e| e.to_string())?;
            }
        }
        Err("refresh did not finish".into())
    }
}
