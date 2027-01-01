use super::super::{
    AlbumSummary, BrowserOptions, Grouping, PhotoTile, ReadTx, Result, SessionSnapshot, albums,
    bounded, gallery, masks,
};
use crate::{
    albums::AlbumKey,
    domain::{AssetKey, Provider},
};
use suwop_repository::organization::AlbumPresence;

pub(super) const KEY_LIMIT: u32 = 100;
const PIN_LIMIT: u32 = 50;

/// The photos that these copies belong to now. Copies that are not shown are left out.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetTiles {
    pub keys: Vec<AssetKey>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetTile {
    pub key: AssetKey,
    /// Names this copy in `RecordGroup::Assets`.
    pub asset: i64,
    pub tile: PhotoTile,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PinnedAlbums {
    pub keys: Vec<AlbumKey>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PinnedAlbum {
    pub key: AlbumKey,
    /// Absent unless the album can be read now and shows a photo.
    pub album: Option<AlbumSummary>,
    /// The library was listed completely and no longer has this album.
    pub gone: bool,
}

fn count(keys: usize) -> u32 {
    u32::try_from(keys).unwrap_or(u32::MAX)
}

impl AssetTiles {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<Vec<AssetTile>> {
        bounded(count(self.keys.len()), KEY_LIMIT)?;
        let current = masks(tx, s)?.0;
        let browse = gallery::browse(tx, s, &BrowserOptions::default(), Grouping::All)?;
        let mut result = Vec::with_capacity(self.keys.len());
        for key in &self.keys {
            let Some((photo, asset)) = tx.shown_asset(current, s.apple_ok, key)? else {
                continue;
            };
            if let Some(tile) = browse.tiles(&[photo])?.pop() {
                result.push(AssetTile {
                    key: key.clone(),
                    asset,
                    tile: tile.into(),
                });
            }
        }
        Ok(result)
    }
}

impl PinnedAlbums {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<PinnedAlbum>> {
        bounded(count(self.keys.len()), PIN_LIMIT)?;
        let access = albums::access(tx, s)?;
        self.keys
            .iter()
            .map(|key| {
                let name = (key.provider, key.scope.as_str(), key.album_id.as_str());
                let mut rows = tx.albums_page(s.apple_ok, access, (0, 0), 1, Some(name), None)?;
                rows.retain(|row| row.readable);
                let presence = tx.album_presence(access, name.0, name.1, name.2)?;
                let is_open = s.apple_ok || key.provider != Provider::Apple;
                Ok(PinnedAlbum {
                    key: key.clone(),
                    album: albums::summaries(tx, s, rows)?
                        .pop()
                        .filter(|album| album.visible_count > 0),
                    gone: is_open && presence == AlbumPresence::Gone,
                })
            })
            .collect()
    }
}
