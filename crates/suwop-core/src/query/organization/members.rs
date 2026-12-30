use super::super::{
    BrowserOptions, Grouping, PhotoTile, ReadTx, Result, SessionSnapshot, bounded, gallery, masks,
};
use crate::domain::AssetKey;

pub(super) const KEY_LIMIT: u32 = 100;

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
