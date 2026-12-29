use super::{
    CatalogFixture, Command, Deserialize, Effect, Event, Gate, LIBRARY_UNCERTAIN, LibraryReadiness,
    Model, Provider, ScanAccess, Serialize, Suwop, UnifiedPhoto, can_transfer, library_readiness,
    ordinary_revision, public_messages,
};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    pub library_readiness: LibraryReadiness,
    pub content_change_independent_providers: Vec<crate::domain::Provider>,
    pub transfer_targets: Vec<crate::transfer_presentation::TransferTarget>,
    pub move_sources:
        std::collections::BTreeMap<String, Vec<crate::browser::GalleryDestinationKey>>,
    pub import_notices: Vec<crate::external_import::ImportNotice>,
    pub external_imports: Vec<crate::external_import::ImportJournal>,
    pub metadata_restore_availability: Vec<crate::metadata::MetadataRestoreAvailability>,
    pub metadata_operations: Vec<crate::metadata::MetadataRecord>,
    pub ordinary_live_image_pending:
        Vec<crate::immich_live_writes::ordinary_images::PairImagePending>,
    pub ordinary_live_images: Vec<crate::immich_live_writes::ordinary_images::PairImageAccess>,
    pub live_placement_cleanup: Option<crate::immich_live_writes::LivePlacementCleanup>,
    pub ordinary_live_progress:
        Option<crate::immich_live_writes::ordinary_runtime::OrdinaryLiveReadProgress>,
    pub live_placement_candidates: Vec<crate::domain::AssetKey>,
    pub ordinary_live_actions:
        Vec<crate::immich_live_writes::ordinary_runtime::OrdinaryLivePairAction>,
    pub live_placement_history: crate::immich_live_writes::LivePlacementHistory,
    pub live_keep_prompt: Option<crate::immich_live_writes::LiveKeepPrompt>,
    pub ordinary_live_pairs: Vec<crate::immich_live_writes::ordinary::PairPresentation>,
    pub live_placement_prompt: Option<crate::immich_live_writes::LivePlacementPrompt>,
    pub private_media_cleanup: Vec<crate::private_media_cleanup::PrivateMediaCleanupView>,
    pub immich_live_resources: Option<crate::immich_live_resources::ImmichLiveResourcesView>,
    pub ordinary_selected_presentation: Vec<crate::ordinary_selected::OrdinarySelectedPresentation>,
    pub ordinary_selected_pending: Vec<crate::ordinary_selected::OrdinarySelectedImageRequest>,
    pub ordinary_selected_images: Vec<crate::ordinary_selected::OrdinarySelectedImageAccess>,
    pub ordinary_selected_generation: u64,
    pub immich_archive_view: crate::immich_archive::ImmichArchiveView,
    pub immich_archive_actions: Vec<crate::immich_archive::ImmichArchiveActionHint>,
    pub ordinary_content_keys: Vec<crate::domain::AssetKey>,
    pub private_content_revision: String,
    pub immich_visibility_actions: Vec<crate::immich_visibility::ImmichVisibilityActionHint>,
    pub immich_visibility_view: crate::immich_visibility::ImmichVisibilityView,
    pub immich_locked_view: crate::immich_locked::ImmichLockedView,
    pub protected_view: crate::protection::ProtectedView,
    pub apple_visibility_hide_keys: Vec<crate::domain::AssetKey>,
    pub preview_choices: std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>>,
    pub remote_version: Option<crate::immich::Version>,
    pub editing_targets: std::collections::BTreeMap<String, Vec<crate::editing::EditingTarget>>,
    pub metadata_targets: std::collections::BTreeMap<String, Vec<crate::metadata::MetadataTarget>>,
    pub preview_sources: std::collections::BTreeMap<String, crate::domain::AssetKey>,
    pub media: std::collections::BTreeMap<String, crate::media::PlaybackKind>,
    pub albums: Vec<crate::albums::AlbumView>,
    pub organization: crate::organization::OrganizationView,
    pub gallery_destinations: Vec<crate::browser::GalleryDestination>,
    pub gallery_selection: crate::gallery_selection::GallerySelection,
    pub browser: crate::browser::BrowserView,
    pub state: crate::privacy::PublishedLibrary,
    pub photos: Vec<UnifiedPhoto>,
    pub apple_scan_active: bool,
    pub busy: bool,
    pub status: String,
    pub error: Option<String>,
    pub server_version: Option<String>,
    pub can_transfer: bool,
    pub pending_apple_count: usize,
    pub move_blockers: std::collections::BTreeMap<String, Vec<String>>,
}
impl TestApp {
    fn transfer_queries(
        model: &Model,
    ) -> (
        std::collections::BTreeMap<String, Vec<String>>,
        Vec<crate::transfer_presentation::TransferTarget>,
    ) {
        let session = crate::session::SessionSnapshot::from_model(model);
        model
            .catalog
            .read(|tx| {
                let receipts = crate::query::Receipts {
                    after: None,
                    limit: 100,
                }
                .read(tx, &session, 0)?;
                let targets = crate::query::TransferTargets {}.read(tx, &session, 0)?;
                Ok((
                    receipts
                        .into_iter()
                        .filter(|r| {
                            tx.receipt(&r.id).is_ok_and(|row| {
                                row.is_some_and(|row| {
                                    let keys = row
                                        .value
                                        .source
                                        .iter()
                                        .chain(&row.value.destination)
                                        .map(|a| a.key.clone())
                                        .collect::<Vec<_>>();
                                    tx.fences(&keys).is_ok_and(|f| {
                                        !f.iter().any(|(_, kind)| {
                                            use suwop_repository::fences::FenceKind;
                                            matches!(
                                                kind,
                                                FenceKind::AppProtected
                                                    | FenceKind::LiveHeld
                                                    | FenceKind::ImmichVisibility
                                            )
                                        })
                                    })
                                })
                            })
                        })
                        .map(|r| (r.id, r.move_blockers))
                        .collect(),
                    targets,
                ))
            })
            .unwrap_or_default()
    }
    fn inspect(model: &TestLibrary) -> Inspection {
        let can_transfer = can_transfer(model);
        let ordinary = crate::journal_store::published(model);
        let (move_blockers, transfer_targets) = Self::transfer_queries(model);
        let operation_public = crate::privacy::PublishedLibrary::from_canonical(&ordinary);
        let public = paired_public_library(model, &ordinary, &operation_public);
        let photos = crate::display_catalog::photos(&public.snapshots, &public.receipts);
        let preview_choices = photo_preview_choices(model, &public, &photos);
        let displayed_dates = displayed_dates(&preview_choices);
        let (ordinary_content_keys, private_content_revision) =
            ordinary_projection(model, &operation_public);
        let descriptions = public_descriptions(model, &photos, &ordinary_content_keys);
        let (status, error) = public_messages(model);
        let metadata_operations = public_metadata(model, &ordinary_content_keys);
        let gallery_destinations = crate::browser::gallery_destinations(&public);
        let move_sources = crate::transfer_presentation::move_sources(&public, &photos);
        Inspection {
            library_readiness: library_readiness(model),
            content_change_independent_providers: vec![crate::domain::Provider::Immich],
            transfer_targets,
            move_sources,
            apple_scan_active: model.apple_scan_active(),
            import_notices: crate::external_import::history::notices(model, &ordinary_content_keys),
            external_imports: public_imports(model, &ordinary_content_keys),
            metadata_restore_availability: public_metadata_restore(model, &metadata_operations),
            metadata_operations,
            live_placement_cleanup: crate::immich_live_writes::runtime::cleanup(model),
            ordinary_live_image_pending: crate::immich_live_writes::ordinary_images::pending(model),
            ordinary_live_images: crate::immich_live_writes::ordinary_images::images(model),
            ordinary_live_progress: crate::immich_live_writes::ordinary_runtime::progress(model),
            live_placement_candidates: crate::immich_live_writes::runtime::history::candidates(
                model,
                &operation_public,
            ),
            ordinary_live_actions: crate::immich_live_writes::ordinary_runtime::actions(model),
            live_placement_history: crate::immich_live_writes::runtime::history::view(model),
            live_keep_prompt: crate::immich_live_writes::runtime::recovery::prompt(model),
            ordinary_live_pairs: crate::immich_live_writes::ordinary_runtime::presentations(model),
            live_placement_prompt: crate::immich_live_writes::runtime::prompt(model),
            private_media_cleanup: crate::private_media_cleanup::projection(model),
            ordinary_selected_presentation: crate::ordinary_selected::presentations(model),
            ordinary_selected_images: crate::ordinary_selected::images(model),
            ordinary_selected_pending: crate::ordinary_selected::pending(model),
            ordinary_selected_generation: crate::ordinary_selected::generation(model),
            organization: organization_view(model, &operation_public, &ordinary_content_keys),
            gallery_destinations,
            gallery_selection: crate::gallery_selection::reconcile(
                &photos,
                &ordinary_content_keys,
                &crate::gallery_selection::projected_keys(model),
            ),
            ordinary_content_keys,
            private_content_revision,
            immich_archive_view: crate::immich_archive::view(model),
            immich_archive_actions: crate::immich_archive::actions_for_public(
                model,
                &ordinary,
                &operation_public,
            ),
            immich_visibility_actions: crate::immich_visibility::actions_for_public(
                model,
                &ordinary,
                &operation_public,
            ),
            immich_visibility_view: crate::immich_visibility::view(model),
            immich_live_resources: crate::immich_live_resources::view(model),
            immich_locked_view: crate::immich_locked::inspection(model),
            protected_view: crate::protection::view(model),
            apple_visibility_hide_keys: apple_visibility_hide_keys(model, &ordinary),
            remote_version: model.session.as_ref().map(|s| s.version.clone()),
            editing_targets: public_editing_targets(model, &photos, &operation_public),
            metadata_targets: public_metadata_targets(model, &photos, &operation_public),
            preview_sources: public_preview_sources(&preview_choices),
            preview_choices,
            media: public_media(&photos),
            albums: crate::albums::views_for_picker(
                &public.albums,
                &photos,
                &public.snapshots,
                model.album_candidate_key.as_ref(),
            ),
            browser: crate::browser::browse_with_descriptions(
                &photos,
                &model.browser,
                &displayed_dates,
                &descriptions,
            ),
            photos,
            pending_apple_count: pending_apple_count(&public),
            state: with_apple_visibility_availability(model, public),
            busy: model.busy,
            status,
            error,
            server_version: model.session.as_ref().map(|s| s.version.description()),
            can_transfer,
            move_blockers,
        }
    }
}
fn with_apple_visibility_availability(
    model: &Model,
    mut public: crate::privacy::PublishedLibrary,
) -> crate::privacy::PublishedLibrary {
    if model.write_gate().blocks(Gate::LibraryWorkflow) {
        for record in &mut public.apple_visibility_operations {
            record.can_inspect = false;
            record.can_unhide = false;
        }
    }
    public
}

fn public_metadata_restore(
    model: &Model,
    records: &[crate::metadata::MetadataRecord],
) -> Vec<crate::metadata::MetadataRestoreAvailability> {
    if model.write_gate().blocks(Gate::LibraryWorkflow) {
        vec![]
    } else {
        crate::metadata::restore_availability(records)
    }
}

fn public_metadata_targets(
    model: &Model,
    photos: &[UnifiedPhoto],
    public: &crate::privacy::PublishedLibrary,
) -> std::collections::BTreeMap<String, Vec<crate::metadata::MetadataTarget>> {
    let access = crate::metadata::MetadataAccess::new(&public.snapshots);
    let blocked = model.write_gate().blocks(Gate::LibraryWorkflow);
    photos
        .iter()
        .map(|photo| {
            let mut targets = access.targets(photo);
            if blocked {
                for target in &mut targets {
                    target.can_remove_location = false;
                    target
                        .disabled_reason
                        .get_or_insert_with(|| LIBRARY_UNCERTAIN.into());
                }
            }
            (crate::browser::photo_id(photo), targets)
        })
        .collect()
}

fn public_preview_sources(
    choices: &std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>>,
) -> std::collections::BTreeMap<String, crate::domain::AssetKey> {
    choices
        .iter()
        .filter_map(|(id, choices)| {
            crate::media::selected_preview(choices).map(|key| (id.clone(), key))
        })
        .collect()
}

fn public_editing_targets(
    model: &Model,
    photos: &[UnifiedPhoto],
    public: &crate::privacy::PublishedLibrary,
) -> std::collections::BTreeMap<String, Vec<crate::editing::EditingTarget>> {
    let access = crate::editing::EditingAccess::new(&public.snapshots, &model.roster().apple_scope);
    let blocked = model.write_gate().blocks(Gate::LibraryWorkflow);
    photos
        .iter()
        .map(|photo| {
            let mut targets = access.targets(photo);
            if blocked {
                for target in &mut targets {
                    target
                        .disabled_reason
                        .get_or_insert_with(|| LIBRARY_UNCERTAIN.into());
                }
            }
            (crate::browser::photo_id(photo), targets)
        })
        .collect()
}

fn organization_view(
    model: &Model,
    public: &crate::privacy::PublishedLibrary,
    keys: &[crate::domain::AssetKey],
) -> crate::organization::OrganizationView {
    let mut view = if model.organization_reference.is_some() {
        crate::organization::project(
            &public.snapshots,
            keys,
            model.organization_reference.as_ref(),
            model.organization_error.as_ref(),
        )
    } else {
        crate::organization::OrganizationView {
            error: model.organization_error.clone(),
            ..crate::organization::OrganizationView::default()
        }
    };
    view.people = crate::organization_people::view(model);
    view
}

fn pending_apple_count(public: &crate::privacy::PublishedLibrary) -> usize {
    public
        .snapshots
        .iter()
        .filter(|s| matches!(s.provider, Provider::Apple | Provider::Amazon))
        .flat_map(|s| &s.assets)
        .filter(|a| !a.fingerprints_complete())
        .count()
}
fn apple_visibility_hide_keys(
    model: &Model,
    ordinary: &CatalogFixture,
) -> Vec<crate::domain::AssetKey> {
    if model.ready && !model.busy && !model.write_gate().blocks(Gate::LibraryWorkflow) {
        crate::apple_visibility::hide_keys(ordinary)
    } else {
        vec![]
    }
}
fn displayed_dates(
    previews: &std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>>,
) -> std::collections::BTreeMap<String, Option<f64>> {
    previews
        .iter()
        .map(|(id, choices)| {
            (
                id.clone(),
                choices
                    .iter()
                    .find(|c| c.selected)
                    .and_then(|c| c.captured_at),
            )
        })
        .collect()
}
fn ordinary_projection(
    model: &Model,
    public: &crate::privacy::PublishedLibrary,
) -> (Vec<crate::domain::AssetKey>, String) {
    (
        ordinary_keys(public),
        ordinary_revision(
            model.session.as_ref().map(|s| s.scope.as_str()),
            model
                .ordinary_generation
                .load(std::sync::atomic::Ordering::SeqCst),
        ),
    )
}
fn ordinary_keys(public: &crate::privacy::PublishedLibrary) -> Vec<crate::domain::AssetKey> {
    let keys: Vec<_> = public
        .snapshots
        .iter()
        .filter(|snapshot| snapshot.access != crate::domain::ScanAccess::Unavailable)
        .flat_map(|snapshot| {
            snapshot
                .assets
                .iter()
                .filter(|asset| asset.content_visible())
                .map(|asset| asset.key.clone())
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    keys
}

fn paired_public_library(
    model: &Model,
    ordinary: &CatalogFixture,
    operation_public: &crate::privacy::PublishedLibrary,
) -> crate::privacy::PublishedLibrary {
    let mut public =
        crate::ordinary_selected::public_library_from(model, ordinary, operation_public.clone());
    // Fresh pair proofs extend display only. Operation permissions continue
    // to use canonical operation_public and its historical mutation fences.
    for asset in crate::immich_live_writes::ordinary_runtime::assets(model) {
        if let Some(snapshot) = public.snapshots.iter_mut().find(|snapshot| {
            snapshot.provider == asset.key.provider
                && snapshot.scope == asset.key.scope
                && snapshot.access == crate::domain::ScanAccess::Full
        }) {
            snapshot.assets.retain(|prior| prior.key != asset.key);
            snapshot.assets.push(asset);
        }
    }
    public
}

fn public_media(
    photos: &[UnifiedPhoto],
) -> std::collections::BTreeMap<String, crate::media::PlaybackKind> {
    photos
        .iter()
        .filter_map(|photo| {
            crate::media::kind(photo).map(|kind| (crate::browser::photo_id(photo), kind))
        })
        .collect()
}

fn preview_keys(
    tx: &suwop_repository::ReadTx<'_>,
) -> Result<Vec<crate::domain::AssetKey>, suwop_repository::StoreError> {
    tx.preview_keys()
}
fn photo_preview_choices(
    model: &Model,
    public: &crate::privacy::PublishedLibrary,
    photos: &[UnifiedPhoto],
) -> std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>> {
    let preview_access =
        crate::media::PreviewAccess::with_connections(public, model.session.as_ref());
    let preferences = model.catalog.read(preview_keys).unwrap_or_default();
    let choices: std::collections::BTreeMap<_, _> = photos
        .iter()
        .map(|p| {
            (
                crate::browser::photo_id(p),
                preview_access.choices(p, &preferences),
            )
        })
        .collect();
    choices
}

fn public_descriptions(
    model: &Model,
    photos: &[UnifiedPhoto],
    ordinary_content_keys: &[crate::domain::AssetKey],
) -> std::collections::BTreeMap<String, String> {
    let records = crate::journal_store::metadata(model);
    let ordinary_content_keys: std::collections::BTreeSet<_> =
        ordinary_content_keys.iter().collect();
    photos
        .iter()
        .map(|photo| {
            let text = photo
                .assets
                .iter()
                .filter(|asset| ordinary_content_keys.contains(&asset.key))
                .filter_map(|asset| crate::metadata::description_for(&asset.key, &records))
                .collect::<Vec<_>>()
                .join(" ");
            (crate::browser::photo_id(photo), text)
        })
        .collect()
}

fn public_imports(
    model: &Model,
    ordinary_content_keys: &[crate::domain::AssetKey],
) -> Vec<crate::external_import::ImportJournal> {
    crate::journal_store::imports(model)
        .iter()
        .filter(|record| {
            let scope_valid = match record.destination {
                Provider::Apple => record.destination_scope == model.roster().apple_scope,
                Provider::Immich => model
                    .session
                    .as_ref()
                    .is_some_and(|session| session.scope == record.destination_scope),
                Provider::Amazon => false,
            };
            scope_valid
                && record
                    .source_keys
                    .iter()
                    .chain(&record.destination_keys)
                    .all(|key| ordinary_content_keys.contains(key))
        })
        .cloned()
        .collect()
}

fn public_metadata(
    model: &Model,
    ordinary_content_keys: &[crate::domain::AssetKey],
) -> Vec<crate::metadata::MetadataRecord> {
    crate::journal_store::metadata(model)
        .iter()
        .filter(|record| {
            !record.keys.is_empty()
                && record
                    .keys
                    .iter()
                    .all(|key| ordinary_content_keys.contains(key))
        })
        .cloned()
        .collect()
}

#[derive(Debug, Default)]
pub struct TestApp;
impl crux_core::App for TestApp {
    type Event = Event;
    type Model = TestLibrary;
    type ViewModel = Inspection;
    type Effect = Effect;
    fn update(&self, event: Event, model: &mut TestLibrary) -> Command<Effect, Event> {
        if matches!(
            event,
            Event::Finished { ready: true, .. }
                | Event::Progress { .. }
                | Event::AppleChanged
                | Event::AppleHistoryChanged { .. }
        ) {
            model.state = CatalogFixture::default();
        }
        Suwop.update(event, model)
    }
    fn view(&self, model: &TestLibrary) -> Inspection {
        Self::inspect(model)
    }
}

#[derive(Debug, Default)]
pub struct TestLibrary {
    pub state: CatalogFixture,
    pub model: Model,
}
impl From<Model> for TestLibrary {
    fn from(model: Model) -> Self {
        Self {
            model,
            state: CatalogFixture::default(),
        }
    }
}
impl TestLibrary {
    #[must_use]
    pub fn with_catalog(catalog: std::sync::Arc<suwop_repository::Catalog>) -> Self {
        Self {
            model: Model::with_catalog(catalog),
            state: CatalogFixture::default(),
        }
    }
}
impl std::ops::Deref for TestLibrary {
    type Target = Model;
    fn deref(&self) -> &Model {
        &self.model
    }
}
impl std::ops::DerefMut for TestLibrary {
    fn deref_mut(&mut self) -> &mut Model {
        &mut self.model
    }
}

impl CatalogFixture {
    pub fn install(&self, model: &Model) -> Result<(), suwop_repository::CommitError> {
        let access = &model.access;
        model.catalog.write(|tx| {
            if !self.apple_scope.is_empty() && tx.read().kv::<String>("apple.scope")?.is_none() {
                tx.put_kv("apple.scope", &self.apple_scope, None)?;
            }
            tx.put_connections(self)?;
            if let Some(clipboard) = &self.edit_clipboard {
                tx.put_kv("edit.clipboard", clipboard, None)?;
            }
            for snapshot in &self.snapshots {
                tx.fixture_snapshot(snapshot)?;
                if snapshot.provider == Provider::Apple {
                    tx.set_apple_gate(snapshot.access != ScanAccess::Unavailable)?;
                }
            }
            for snapshot in &self.albums {
                use suwop_repository::StoreError;
                let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
                tx.put_album_scope(scope, snapshot.access, &snapshot.collections)?;
                for (ordinal, album) in snapshot.albums.iter().enumerate() {
                    let id = tx.put_album(
                        scope,
                        &album.key.album_id,
                        i64::try_from(ordinal).map_err(|_| StoreError::Invalid)?,
                        &album.title,
                        &album.permissions,
                    )?;
                    for (index, batch) in album.members.chunks(512).enumerate() {
                        let ids = batch.iter().map(|k| k.asset_id.clone()).collect::<Vec<_>>();
                        tx.put_members(
                            id,
                            i64::try_from(index * 512).map_err(|_| StoreError::Invalid)?,
                            &ids,
                        )?;
                    }
                }
            }
            if let Some(trash) = &self.trash {
                let scope = tx.scope(Provider::Immich, &trash.scope)?;
                tx.put_kv("fixture.trash", &trash.scope, None)?;
                for item in &trash.items {
                    tx.append_trash(scope, &item.identity.key.asset_id, item)?;
                }
                if trash.verified {
                    access.set_verified_trash(Some(trash.scope.clone()));
                }
            }
            macro_rules! seed {
                ($($field:ident),*) => {
                    $(for row in &self.$field {
                        tx.fixture_journal(row)?;
                    })*
                }
            }
            seed!(
                protected_entries,
                apple_visibility_operations,
                immich_visibility_operations,
                immich_live_operations,
                immich_live_unstarted_closures,
                upload_intents,
                pending_uploads,
                pending_edit_pastes,
                amazon_uploads,
                metadata_operations,
                external_imports,
                pending_trash,
                pending_apple_trash
            );
            for receipt in &self.receipts {
                tx.fixture_receipt(receipt)?;
            }
            Ok(())
        })?;
        Ok(())
    }
}
