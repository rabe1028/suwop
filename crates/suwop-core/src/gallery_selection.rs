//! Ephemeral gallery selection follows exact physical members, never row overlap.
//! Search/sort are presentation only. Catalog regrouping cannot select new keys.
use std::collections::BTreeSet;

use crate::{
    app::{Event, Model},
    browser::photo_id,
    domain::{AssetKey, UnifiedPhoto},
};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GallerySelection {
    pub keys: Vec<AssetKey>,
    #[serde(rename = "photoIDs")]
    pub photo_ids: Vec<String>,
}

/// Only fully selected, currently authorized groups survive. In particular A
/// selected before A+B merges becomes empty, rather than acquiring B.
#[must_use]
pub fn reconcile(
    photos: &[UnifiedPhoto],
    authorized: &[AssetKey],
    selected: &BTreeSet<AssetKey>,
) -> GallerySelection {
    if selected.is_empty() {
        return GallerySelection::default();
    }
    let authorized: BTreeSet<_> = authorized.iter().collect();
    let mut keys = BTreeSet::new();
    let mut photo_ids = Vec::new();
    for photo in photos {
        if !photo.assets.is_empty()
            && photo
                .assets
                .iter()
                .all(|asset| selected.contains(&asset.key) && authorized.contains(&asset.key))
        {
            keys.extend(photo.assets.iter().map(|asset| asset.key.clone()));
            photo_ids.push(photo_id(photo));
        }
    }
    GallerySelection {
        keys: keys.into_iter().collect(),
        photo_ids,
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SelectionCommand {
    Share {
        id: String,
    },
    ShareCurrentImages {
        id: String,
        remove_location: bool,
    },
    Favorite {
        value: bool,
    },
    Copy {
        destination: crate::browser::GalleryDestinationKey,
        intent: crate::domain::TransferIntent,
        id: String,
        now: f64,
    },
    Duplicate {
        destination: crate::domain::Provider,
        current: bool,
        id: String,
        now: f64,
    },
    PasteEdits {
        id: String,
    },
    EditMetadata {
        edit: crate::metadata::MetadataEdit,
        id: String,
    },
    HideApple {
        id: String,
    },
    TrashApple {
        id: String,
    },
    TrashImmich {
        id: String,
    },
    Protect {
        #[serde(rename = "operationID")]
        operation_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
    },
    Album {
        key: crate::albums::AlbumKey,
        add: bool,
    },
}

pub(crate) const ACTION_LIMIT: u32 = 512;

impl SelectionCommand {
    pub(crate) fn resolve(self, model: &Model) -> Result<Event, suwop_catalog::StoreError> {
        use crate::domain::{Provider, ScanAccess};
        use suwop_catalog::StoreError;
        if model.busy || !model.ready {
            return Err(StoreError::Stale);
        }
        let (keys, expected_apple) = model.catalog.read(|tx| {
            let count = tx.selection_counts(true)?.1;
            if count > ACTION_LIMIT {
                return Err(StoreError::Invalid);
            }
            let mut keys = Vec::new();
            let mut witnesses = Vec::new();
            let mut after = 0;
            loop {
                let page = tx.selected_page(after)?;
                if page.is_empty() {
                    break;
                }
                for (pk, key) in page {
                    after = pk;
                    if model.access.access(key.provider, &key.scope) == ScanAccess::Unavailable {
                        return Err(StoreError::Stale);
                    }
                    if matches!(self, Self::Favorite { .. }) && key.provider == Provider::Apple {
                        let asset = tx.asset(&key)?.ok_or(StoreError::Stale)?;
                        witnesses.push(crate::apple_write::AppleFavoriteWitness::from(&asset));
                    }
                    if keys.len() >= ACTION_LIMIT as usize {
                        return Err(StoreError::Invalid);
                    }
                    keys.push(key);
                }
            }
            if keys.is_empty() || usize::try_from(count).ok() != Some(keys.len()) {
                return Err(StoreError::Stale);
            }
            Ok((keys, witnesses))
        })?;
        let mut keys = keys;
        match self {
            Self::TrashApple { .. } | Self::HideApple { .. } => {
                keys.retain(|k| k.provider == Provider::Apple);
            }
            Self::TrashImmich { .. } => keys.retain(|k| k.provider == Provider::Immich),
            _ => {}
        }
        if keys.is_empty() {
            return Err(StoreError::Stale);
        }
        Ok(self.event(keys, expected_apple))
    }
    fn event(
        self,
        keys: Vec<AssetKey>,
        expected_apple: Vec<crate::apple_write::AppleFavoriteWitness>,
    ) -> Event {
        match self {
            Self::Share { id } => Event::Share { keys, id },
            Self::ShareCurrentImages {
                id,
                remove_location,
            } => Event::ShareCurrentImages {
                keys,
                id,
                remove_location,
            },
            Self::Favorite { value } => Event::SetFavorite {
                keys,
                value,
                expected_apple,
            },
            Self::Copy {
                destination,
                intent,
                id,
                now,
            } => Event::CopyToConnection {
                keys,
                destination,
                intent,
                id,
                now,
            },
            Self::Duplicate {
                destination,
                current,
                id,
                now,
            } => Event::Duplicate {
                keys,
                destination,
                current,
                id,
                now,
            },
            Self::PasteEdits { id } => Event::PasteSelectedPhotoEdits { anchors: keys, id },
            Self::EditMetadata { edit, id } => Event::EditMetadata { keys, edit, id },
            Self::HideApple { id } => Event::HideApple { keys, id },
            Self::TrashApple { id } => Event::TrashApple { keys, id },
            Self::TrashImmich { id } => Event::ChangeTrash {
                keys,
                action: crate::trash::TrashAction::Trash,
                id,
            },
            Self::Protect {
                operation_id,
                grant_id,
            } => Event::ProtectPhotos {
                keys,
                operation_id,
                grant_id,
            },
            Self::Album { key, add } => Event::EditAlbum {
                key,
                edit: crate::albums::AlbumEdit {
                    action: if add {
                        crate::albums::AlbumAction::Add
                    } else {
                        crate::albums::AlbumAction::Remove
                    },
                    title: None,
                    keys,
                },
            },
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn projected_keys(model: &Model) -> BTreeSet<AssetKey> {
    model
        .catalog
        .read(|tx| {
            let mut keys = BTreeSet::new();
            let mut cursor = 0;
            loop {
                let page = tx.selected_page(cursor)?;
                if page.is_empty() {
                    return Ok(keys);
                }
                for (pk, key) in page {
                    cursor = pk;
                    keys.insert(key);
                }
            }
        })
        .unwrap_or_default()
}
fn clear_rows(tx: &mut suwop_catalog::WriteTx<'_>) -> Result<(), suwop_catalog::StoreError> {
    tx.clear_selection()
}
fn clear(model: &mut Model) {
    if model
        .catalog
        .read(|tx| tx.selected_page(0))
        .is_ok_and(|rows| rows.is_empty())
    {
        return;
    }
    if model.catalog.write(clear_rows).is_err() {
        model.access.mark_uncertain();
    }
}
/// Explicit clicks carry the displayed IDs at click time, including select-all.
/// Do not reinterpret a delayed select-all as a wildcard over a newer catalog.
pub(crate) fn update(event: &Event, model: &mut Model) -> bool {
    match event {
        event if event.changes_connections() => {
            clear(model);
            false
        }
        Event::ChangeSelection { change } => {
            let session = crate::session::SessionSnapshot::from_model(model);
            if change.apply(&model.catalog, &session).is_err() {
                model.error = Some("選択を更新できません。一覧を更新してください。".into());
            }
            true
        }
        Event::ClearGallerySelection => {
            clear(model);
            true
        }
        Event::SelectGalleryPhotos {
            photo_ids,
            selected,
        } => {
            apply_selection(model, photo_ids, Some(*selected));
            true
        }
        Event::ToggleGalleryPhoto { photo_id } => {
            apply_selection(model, std::slice::from_ref(photo_id), None);
            true
        }
        _ => false,
    }
}

fn apply_selection(model: &mut Model, photo_ids: &[String], explicit: Option<bool>) {
    use crate::domain::{Presence, Provider};
    let session = crate::session::SessionSnapshot::from_model(model);
    let result = model.catalog.write(|tx| {
        for requested in photo_ids {
            for (provider, scope, access) in session.roster.iter() {
                if *access == crate::domain::ScanAccess::Unavailable {
                    continue;
                }
                let label = match provider {
                    Provider::Apple => "apple",
                    Provider::Immich => "immich",
                    Provider::Amazon => "amazon",
                };
                let Some(rest) = requested.strip_prefix(&format!("{label}|{scope}|")) else {
                    continue;
                };
                for end in rest
                    .match_indices('+')
                    .map(|(i, _)| i)
                    .chain(std::iter::once(rest.len()))
                {
                    let key = AssetKey {
                        provider: *provider,
                        scope: scope.clone(),
                        asset_id: rest[..end].into(),
                    };
                    let Some(id) = tx.read().visible_id(&key, session.apple_ok)? else {
                        continue;
                    };
                    let members = tx.read().photo_members(id, session.apple_ok)?;
                    if members.iter().any(|m| {
                        !m.operable
                            || model
                                .access
                                .access(m.asset.key.provider, &m.asset.key.scope)
                                == crate::domain::ScanAccess::Unavailable
                    }) {
                        continue;
                    }
                    let photo = UnifiedPhoto {
                        assets: members.into_iter().map(|m| m.asset).collect(),
                        presence: Presence::Unverified,
                    };
                    if photo_id(&photo) == *requested {
                        let selected = explicit.unwrap_or(!tx.read().selected(id)?);
                        tx.select_photos(&[id], selected)?;
                        break;
                    }
                }
            }
        }
        Ok(())
    });
    if result.is_err() {
        model.access.mark_uncertain();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::TestApp;
    use crate::domain::{AppleVisibility, Presence, Provider, StoredAsset};

    fn key(id: &str) -> AssetKey {
        AssetKey {
            provider: Provider::Apple,
            scope: "generated".into(),
            asset_id: id.into(),
        }
    }

    fn photo(ids: &[&str]) -> UnifiedPhoto {
        UnifiedPhoto {
            presence: Presence::AppleOnly,
            assets: ids
                .iter()
                .map(|id| StoredAsset {
                    key: key(id),
                    name: format!("{id}.jpg"),
                    revision: "1".into(),
                    apple_visibility: AppleVisibility::Visible,
                    immich_parent_revision: None,
                    immich_visibility: None,
                    immich_stack: crate::domain::ImmichStackState::Unknown,
                    immich_stack_membership: None,
                    captured_at: None,
                    modified_at: None,
                    resources: vec![],
                    is_favorite: false,
                    latitude: None,
                    longitude: None,
                    inventory_complete: true,
                    is_offline: false,
                    deletion_blockers: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn partial_merge_retires_keys_and_later_split_cannot_resurrect_them() {
        let mut selected = BTreeSet::from([key("A")]);
        let authorized = vec![key("A"), key("B")];
        let initial = reconcile(&[photo(&["A"]), photo(&["B"])], &authorized, &selected);
        assert_eq!(initial.keys, vec![key("A")]);
        selected = reconcile(&[photo(&["A", "B"])], &authorized, &selected)
            .keys
            .into_iter()
            .collect();
        assert!(selected.is_empty());
        assert_eq!(
            reconcile(&[photo(&["A"]), photo(&["B"])], &authorized, &selected).keys,
            [] as [crate::domain::AssetKey; 0]
        );
    }

    #[test]
    fn fully_selected_merge_and_split_keep_only_previously_selected_authorized_members() {
        let selected = BTreeSet::from([key("A"), key("B"), key("removed")]);
        let authorized = vec![key("A"), key("B"), key("new")];
        assert_eq!(
            reconcile(&[photo(&["A", "B"])], &authorized, &selected).keys,
            vec![key("A"), key("B")]
        );
        assert_eq!(
            reconcile(
                &[photo(&["B"]), photo(&["new"]), photo(&["A"])],
                &authorized,
                &selected
            )
            .keys,
            vec![key("A"), key("B")]
        );
        assert_eq!(
            reconcile(&[photo(&["A", "new"])], &authorized, &selected).keys,
            [] as [crate::domain::AssetKey; 0]
        );
    }

    #[test]
    fn revoked_member_retires_whole_group_and_disappeared_members_are_removed() {
        let selected = BTreeSet::from([key("A"), key("B"), key("gone")]);
        assert_eq!(
            reconcile(&[photo(&["A", "B"])], &[key("A")], &selected).keys,
            [] as [crate::domain::AssetKey; 0]
        );
        assert_eq!(
            reconcile(&[photo(&["A"])], &[key("A")], &selected).keys,
            vec![key("A")]
        );
    }

    #[test]
    fn selection_actions_use_current_rows_and_reject_revoked_access() -> Result<(), String> {
        use crux_core::App;
        let mut model = catalog_model(false);
        let photo_ids = TestApp.view(&model).photos.iter().map(photo_id).collect();
        let _ = TestApp.update(
            Event::SelectGalleryPhotos {
                photo_ids,
                selected: true,
            },
            &mut model,
        );
        let favorite = SelectionCommand::Favorite { value: true };
        let Event::SetFavorite {
            keys,
            expected_apple,
            value,
        } = favorite.clone().resolve(&model).map_err(|_| "favorite")?
        else {
            return Err("favorite".into());
        };
        assert!(value);
        assert_eq!(
            keys.iter().cloned().collect::<BTreeSet<_>>(),
            BTreeSet::from([key("A"), key("B")])
        );
        assert_eq!(expected_apple.len(), 2);
        let share = SelectionCommand::Share { id: "share".into() };
        assert!(
            matches!(share.clone().resolve(&model),Ok(Event::Share{keys:selected,..}) if selected==keys)
        );
        let _ = TestApp.update(Event::AppleChanged, &mut model);
        assert!(share.resolve(&model).is_err());
        assert!(favorite.resolve(&model).is_err());
        Ok(())
    }

    fn catalog_model(merged: bool) -> crate::app::TestLibrary {
        use crate::domain::{LibrarySnapshot, PhotoResource, ResourceRole, ScanAccess};
        let mut model = crate::app::TestLibrary {
            state: crate::app::CatalogFixture {
                apple_scope: "generated".into(),
                schema_version: crate::immich_live_writes::CURRENT_SCHEMA_VERSION,
                ..Default::default()
            },
            model: crate::app::Model {
                ready: true,
                ..Default::default()
            },
        };
        let assets = ["A", "B"]
            .into_iter()
            .enumerate()
            .map(|(index, id)| {
                let mut asset = photo(&[id]).assets.remove(0);
                asset.resources = vec![PhotoResource {
                    id: "original".into(),
                    name: format!("{id}.jpg"),
                    role: ResourceRole::Image,
                    sha1: Some(format!("{:040x}", if merged { 1 } else { index + 1 })),
                    bytes: Some(20),
                }];
                asset
            })
            .collect();
        model.state.snapshots = vec![LibrarySnapshot {
            provider: Provider::Apple,
            scope: "generated".into(),
            scanned_at: Some(0.0),
            assets,
            access: ScanAccess::Full,
        }];
        crate::session::seed(&model.catalog, &model.access, &model.state);
        model
    }

    fn publish_catalog(model: &mut crate::app::TestLibrary, merged: bool) {
        use crux_core::App;
        let mut state = model.state.clone();
        state.snapshots = catalog_model(merged).state.snapshots;
        crate::session::seed(&model.catalog, &model.access, &state);
        let _ = TestApp.update(
            Event::Finished {
                ready: true,
                session: None,
                status: "generated update".into(),
                error: None,
                preview_to_select: None,
            },
            model,
        );
    }

    #[test]
    fn real_reducer_persists_merge_retirement_before_immediate_split_and_revocation()
    -> Result<(), String> {
        use crux_core::App;
        let mut model = catalog_model(false);
        let a = TestApp
            .view(&model)
            .photos
            .into_iter()
            .find(|p| p.assets[0].key == key("A"))
            .ok_or("generated A missing")?;
        let _ = TestApp.update(
            Event::ToggleGalleryPhoto {
                photo_id: photo_id(&a),
            },
            &mut model,
        );
        assert_eq!(TestApp.view(&model).gallery_selection.keys, vec![key("A")]);
        publish_catalog(&mut model, true);
        assert!(
            projected_keys(&model).is_empty(),
            "Retirement must persist during the merge event itself"
        );
        publish_catalog(&mut model, false);
        assert_eq!(
            TestApp.view(&model).gallery_selection.keys,
            [] as [crate::domain::AssetKey; 0]
        );
        let ids = TestApp.view(&model).photos.iter().map(photo_id).collect();
        let _ = TestApp.update(
            Event::SelectGalleryPhotos {
                photo_ids: ids,
                selected: true,
            },
            &mut model,
        );
        assert_eq!(projected_keys(&model), BTreeSet::from([key("A"), key("B")]));
        let _ = TestApp.update(Event::AppleChanged, &mut model);
        assert!(projected_keys(&model).is_empty());
        publish_catalog(&mut model, false);
        assert!(
            TestApp.view(&model).gallery_selection.keys.is_empty(),
            "Regrant cannot restore a prior selection"
        );
        Ok(())
    }

    #[test]
    fn real_reducer_keeps_hidden_selection_and_orders_toggles_without_expanding_stale_select_all() {
        use crux_core::App;
        let mut model = catalog_model(false);
        let ids: Vec<_> = TestApp.view(&model).photos.iter().map(photo_id).collect();
        let _ = TestApp.update(
            Event::SelectGalleryPhotos {
                photo_ids: vec![ids[0].clone()],
                selected: true,
            },
            &mut model,
        );
        let selected = projected_keys(&model).clone();
        let _ = TestApp.update(
            Event::Browse {
                options: crate::browser::BrowserOptions {
                    query: "no-matching-photo".into(),
                    sort: crate::browser::PhotoSort::Name,
                    ..Default::default()
                },
            },
            &mut model,
        );
        let hidden = TestApp.view(&model);
        assert_eq!(hidden.browser.photo_ids, [] as [String; 0]);
        assert_eq!(
            hidden
                .gallery_selection
                .keys
                .into_iter()
                .collect::<BTreeSet<_>>(),
            selected
        );
        let _ = TestApp.update(
            Event::ToggleGalleryPhoto {
                photo_id: ids[0].clone(),
            },
            &mut model,
        );
        let _ = TestApp.update(
            Event::ToggleGalleryPhoto {
                photo_id: ids[0].clone(),
            },
            &mut model,
        );
        assert_eq!(
            projected_keys(&model),
            selected,
            "Two queued clicks toggle twice in Rust"
        );
        publish_catalog(&mut model, true);
        let _ = TestApp.update(
            Event::SelectGalleryPhotos {
                photo_ids: ids,
                selected: true,
            },
            &mut model,
        );
        assert!(
            projected_keys(&model).is_empty(),
            "IDs captured before merge must not select the new group"
        );
    }

    fn benchmark_model(count: u32) -> crate::app::TestLibrary {
        use crate::domain::{LibrarySnapshot, PhotoResource, ResourceRole, ScanAccess};
        let assets = (0..count)
            .map(|index| {
                let mut asset = photo(&[&format!("generated-{index:06}")]).assets.remove(0);
                asset.captured_at = Some(1_600_000_000.0 + f64::from(index) * 86_400.0);
                asset.latitude = Some(35.0 + f64::from(index % 90) * 0.01);
                asset.longitude = Some(139.0 + f64::from(index % 100) * 0.01);
                asset.resources = vec![PhotoResource {
                    id: "original".into(),
                    name: asset.name.clone(),
                    role: ResourceRole::Image,
                    sha1: Some(format!("{index:040x}")),
                    bytes: Some(2048),
                }];
                asset
            })
            .collect();
        crate::app::TestLibrary {
            state: crate::app::CatalogFixture {
                apple_scope: "generated".into(),
                schema_version: crate::immich_live_writes::CURRENT_SCHEMA_VERSION,
                snapshots: vec![LibrarySnapshot {
                    provider: Provider::Apple,
                    scope: "generated".into(),
                    scanned_at: Some(0.0),
                    assets,
                    access: ScanAccess::Full,
                }],
                ..Default::default()
            },
            model: crate::app::Model {
                ready: true,
                ..Default::default()
            },
        }
    }

    fn measure_publication(
        model: &mut crate::app::TestLibrary,
        event: Option<Event>,
    ) -> Result<(crate::app::Inspection, serde_json::Value), serde_json::Error> {
        use crux_core::App;
        let start = std::time::Instant::now();
        if let Some(event) = event {
            let _ = TestApp.update(event, model);
        }
        let view = TestApp.view(model);
        let bytes = serde_json::to_vec(&view)?;
        let size = bytes.len();
        std::hint::black_box(bytes);
        let measurement = serde_json::json!({"milliseconds": start.elapsed().as_secs_f64() * 1000.0, "publication_bytes": size});
        Ok((view, measurement))
    }

    /// Opt-in probe: build once, then execute under the OS peak-RSS tool in a
    /// fresh process. This measures Core publication rather than Swift rendering.
    #[test]
    #[ignore = "generated 10k/100k catalog measurement; run in an independent process"]
    fn generated_catalog_publication_benchmark() -> Result<(), Box<dyn std::error::Error>> {
        use std::io::Write as _;
        let count = std::env::var("SUWOP_BENCH_PHOTOS")
            .ok()
            .map(|value| value.parse::<u32>())
            .transpose()?
            .unwrap_or(10_000);
        assert!([10_000, 100_000].contains(&count));
        let fixture_start = std::time::Instant::now();
        let mut model = benchmark_model(count);
        let fixture_ms = fixture_start.elapsed().as_secs_f64() * 1000.0;
        let (first, publication) = measure_publication(&mut model, None)?;
        assert_eq!(first.photos.len(), usize::try_from(count)?);
        let selected_ids: Vec<_> = first.photos.iter().take(100).map(photo_id).collect();
        drop(first);
        let (search, search_measurement) = measure_publication(
            &mut model,
            Some(Event::Browse {
                options: crate::browser::BrowserOptions {
                    query: "generated-000".into(),
                    ..Default::default()
                },
            }),
        )?;
        let matched = search.browser.photo_ids.len();
        drop(search);
        let (sorted, sort_measurement) = measure_publication(
            &mut model,
            Some(Event::Browse {
                options: crate::browser::BrowserOptions {
                    sort: crate::browser::PhotoSort::Name,
                    ..Default::default()
                },
            }),
        )?;
        assert_eq!(sorted.browser.photo_ids.len(), usize::try_from(count)?);
        drop(sorted);
        let (selected, selection_measurement) = measure_publication(
            &mut model,
            Some(Event::SelectGalleryPhotos {
                photo_ids: selected_ids,
                selected: true,
            }),
        )?;
        assert_eq!(selected.gallery_selection.keys.len(), 100);
        drop(selected);
        let (organized, organization_measurement) = measure_publication(
            &mut model,
            Some(Event::BrowseOrganization {
                reference: crate::organization::OrganizationDate {
                    year: 2026,
                    month: 10,
                    day: 28,
                    time_zone: "Asia/Tokyo".into(),
                },
            }),
        )?;
        writeln!(
            std::io::stdout(),
            "GENERATED_CATALOG_PERFORMANCE {}",
            serde_json::json!({
                "photos": count, "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
                "scope": "Rust full view plus JSON encoding; no Swift decode/render/native IO",
                "cache": "fresh process first publication, then warm same-model scenarios",
                "fixture_ms": fixture_ms, "first_publication": publication,
                "search_update_and_publication": search_measurement, "search_matches": matched,
                "sort_update_and_publication": sort_measurement,
                "selection_update_and_publication": selection_measurement, "selected_keys": 100,
                "organization_update_and_publication": organization_measurement,
                "place_groups": organized.organization.places.len(),
            })
        )?;
        Ok(())
    }
}
