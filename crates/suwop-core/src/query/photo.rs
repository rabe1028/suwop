use super::{
    AlbumKey, AssetKey, BrowserOptions, Cursor, GalleryDestinationKey, Grouping, PhotoTile,
    PhotoTiles, PlaybackKind, Presence, ReadTx, Result, SessionSnapshot, StoreError, StoredAsset,
    albums, gallery, library,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoDetail {
    pub id: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoInfo {
    #[serde(default)]
    pub raw_gaps: Vec<super::RawGap>,
    pub id: i64,
    pub members: Vec<StoredAsset>,
    pub presence: Presence,
    pub preview_choices: Vec<crate::media::PreviewChoice>,
    pub editing_targets: Vec<crate::editing::EditingTarget>,
    pub metadata_targets: Vec<crate::metadata::MetadataTarget>,
    pub move_sources: Vec<GalleryDestinationKey>,
    pub media: Option<PlaybackKind>,
    pub description: String,
    /// The pixels of the copy that represents the photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default)]
    pub copies: Vec<super::PhotoCopy>,
    #[serde(default)]
    pub descriptions: Vec<super::PhotoDescription>,
    pub albums: Vec<AlbumKey>,
    pub operation_keys: Vec<AssetKey>,
    pub apple_hide_keys: Vec<AssetKey>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ViewerPage {
    pub spec: BrowserOptions,
    pub cursor: Cursor,
    pub before: u32,
    pub after: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ViewerItems {
    pub seq: u64,
    pub items: Vec<PhotoTile>,
}
impl ViewerPage {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, seq: u64) -> Result<ViewerItems> {
        if self.before > 8 || self.after > 8 {
            return Err(StoreError::Invalid);
        }
        let b = gallery::browse(tx, s, &self.spec, Grouping::All)?;
        let anchor = (&self.cursor).into();
        let mut seeks = vec![];
        if self.before != 0 {
            b.ordered(Some(&anchor), false, true, |_, seek| {
                seeks.push(seek);
                seeks.len() < self.before as usize
            })?;
            seeks.reverse();
        }
        let end = seeks.len() + self.after as usize;
        let mut current = false;
        b.ordered(Some(&anchor), true, false, |_, seek| {
            current |= seek.id == self.cursor.id && seek.ordinal == self.cursor.ordinal;
            if seeks.len() < end + usize::from(current) {
                seeks.push(seek);
            }
            seeks.len() < end + usize::from(current)
        })?;
        Ok(ViewerItems {
            seq,
            items: b
                .window_tiles(&seeks)?
                .into_iter()
                .map(Into::into)
                .collect(),
        })
    }
}
// photo_members only returns eligible rows. An unsatisfied Immich visibility
// fence therefore implies a presentation grant for this asset in this read
// transaction. Keep it out of the operable roster used by edits and transfers.
fn enable_read_only_previews(
    tx: &ReadTx<'_>,
    choices: &mut [crate::media::PreviewChoice],
    s: &SessionSnapshot,
    snapshots: &[crate::domain::LibrarySnapshot],
) -> Result<()> {
    use suwop_repository::fences::FenceKind;
    let full_immich_scope = s.immich.as_ref().and_then(|(scope, _)| {
        crate::domain::LibrarySnapshot::full_in_scope(
            snapshots,
            crate::domain::Provider::Immich,
            scope,
        )
        .filter(|_| s.ready)
        .map(|snapshot| snapshot.scope.as_str())
    });
    for choice in choices {
        if choice.disabled_reason.is_none()
            || choice.key.provider != crate::domain::Provider::Immich
        {
            continue;
        }
        let holds = tx.fences(std::slice::from_ref(&choice.key))?;
        if holds.iter().any(|(_, kind)| *kind == FenceKind::LiveHeld)
            || (full_immich_scope == Some(choice.key.scope.as_str())
                && !holds.is_empty()
                && holds
                    .iter()
                    .all(|(_, kind)| *kind == FenceKind::ImmichVisibility))
        {
            choice.disabled_reason = None;
        }
    }
    Ok(())
}
impl PhotoDetail {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, seq: u64) -> Result<PhotoInfo> {
        let tile = PhotoTiles {
            ids: vec![self.id],
            spec: None,
        }
        .read(tx, s, seq)?
        .tiles
        .pop()
        .ok_or(StoreError::Stale)?;
        let mut library = library::roster(tx, s)?;
        let mut operation_keys = vec![];
        let mut descriptions = vec![];
        let mut copies = vec![];
        let mut assets = vec![];
        for m in tx.photo_members(self.id, s.apple_ok)? {
            if m.operable {
                operation_keys.push(m.asset.key.clone());
                if let Some(facts) = tx.copy_facts(&m)? {
                    copies.push((m.asset.key.clone(), facts));
                }
                descriptions.extend(m.description);
                if let Some(scope) = library
                    .snapshots
                    .iter_mut()
                    .find(|r| r.provider == m.asset.key.provider && r.scope == m.asset.key.scope)
                {
                    scope.assets.push(m.asset.clone());
                }
            }
            assets.push(m.asset);
        }
        let photo = crate::domain::UnifiedPhoto {
            assets,
            presence: tile.presence,
        };
        let mut preview_choices = crate::media::PreviewAccess::for_roster(
            &library,
            s.immich.as_ref().map(|(scope, v)| (scope.as_str(), v)),
        )
        .choices(&photo, std::slice::from_ref(&tile.preview.key));
        enable_read_only_previews(tx, &mut preview_choices, s, &library.snapshots)?;
        let mut editing_targets =
            crate::editing::targets(&photo, &library.snapshots, &library.apple_scope);
        let mut metadata_targets = crate::metadata::targets(&photo, &library.snapshots);
        let (_, mut sources) =
            crate::transfer_presentation::project(&library, std::slice::from_ref(&photo), &[]);
        let mut move_sources = sources
            .remove(&crate::browser::photo_id(&photo))
            .unwrap_or_default();
        move_sources.retain(|k| {
            photo.assets.iter().all(|a| {
                a.key.provider != k.provider
                    || a.key.scope != k.scope
                    || operation_keys.contains(&a.key)
            })
        });
        if s.gate.library_blocked {
            for t in &mut editing_targets {
                t.disabled_reason = Some("処理状態を確認してください。".into());
            }
            for t in &mut metadata_targets {
                t.can_remove_location = false;
                t.disabled_reason = Some("処理状態を確認してください。".into());
            }
            move_sources.clear();
        }
        let albums = tx.albums_page(
            s.apple_ok,
            albums::access(tx, s)?,
            (0, 0),
            200,
            None,
            Some(self.id),
        )?;
        let apple_hide_keys = hideable_apple_keys(s, &library);
        let (width, height) = super::copies::pixels(&copies, &tile.preview.key);
        let raw_gaps = viewer_gaps(tx, s, &photo.assets, &operation_keys)?;
        Ok(PhotoInfo {
            raw_gaps,
            id: self.id,
            media: crate::media::kind(&photo),
            members: photo.assets,
            presence: tile.presence,
            preview_choices,
            editing_targets,
            move_sources,
            description: descriptions.join(" "),
            width,
            height,
            descriptions: super::copies::descriptions(&metadata_targets, &copies),
            copies: copies.into_iter().map(Into::into).collect(),
            metadata_targets,
            albums: albums.iter().map(albums::key).collect(),
            operation_keys,
            apple_hide_keys,
        })
    }
}

fn hideable_apple_keys(
    s: &SessionSnapshot,
    library: &crate::privacy::PublishedLibrary,
) -> Vec<AssetKey> {
    if !s.ready || s.busy || s.gate.library_blocked {
        return vec![];
    }
    crate::domain::LibrarySnapshot::full_in_scope(
        &library.snapshots,
        crate::domain::Provider::Apple,
        &library.apple_scope,
    )
    .into_iter()
    .flat_map(|scope| scope.assets.iter().map(|asset| asset.key.clone()))
    .collect()
}

fn viewer_gaps(
    tx: &ReadTx<'_>,
    s: &SessionSnapshot,
    assets: &[StoredAsset],
    operation_keys: &[AssetKey],
) -> Result<Vec<super::RawGap>> {
    let mut raw_gaps = Vec::new();
    if let Some((scope, _)) = &s.immich {
        let target = GalleryDestinationKey {
            provider: crate::domain::Provider::Immich,
            scope: scope.clone(),
        };
        for a in assets {
            if a.key.provider == crate::domain::Provider::Apple
                && super::copy::full(s, &a.key.scope, &target)
                && let Some(gap) = super::copy::gap(tx, a, &target)?
                && operation_keys.contains(&gap.jpeg)
                && !super::copy::held(tx, a, &target)?
            {
                raw_gaps.push(gap);
            }
        }
    }
    Ok(raw_gaps)
}
