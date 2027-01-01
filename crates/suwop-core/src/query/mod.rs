mod anchors;
pub mod shared_index;
pub use anchors::*;
mod bursts;
mod changes;
mod conditions;
mod copies;
mod gallery;
mod sections;
mod suggestions;
use crate::{
    browser::BrowserOptions,
    domain::{AssetKey, Presence},
    media::PlaybackKind,
};
pub use bursts::*;
pub use conditions::*;
pub use copies::*;
pub use sections::SectionHint;
use serde::{Deserialize, Serialize};
pub use suggestions::*;
pub use suwop_repository::{Catalog, ReadTx, StoreError};
type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Copy, PartialEq, Eq, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum Grouping {
    All,
    Days,
    Months,
    Years,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GalleryLayout {
    pub spec: BrowserOptions,
    pub grouping: Grouping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DateSections {
    pub spec: BrowserOptions,
    pub grouping: Grouping,
    pub after: Option<Cursor>,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GalleryPage {
    pub spec: BrowserOptions,
    pub grouping: Grouping,
    pub section: Option<i32>,
    pub anchor: Cursor,
    pub skip: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoTiles {
    pub ids: Vec<i64>,
    /// Leaves out photos that no longer meet the conditions of this search. Its content is not compared.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec: Option<BrowserOptions>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PositionOf {
    pub spec: BrowserOptions,
    pub grouping: Grouping,
    pub cursor: Cursor,
    #[serde(default)]
    pub anchors: Vec<Cursor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WindowDelta {
    pub spec: BrowserOptions,
    pub grouping: Grouping,
    pub since: u64,
    pub visible: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WindowLayout {
    pub seq: u64,
    pub total: u32,
    pub counts: LibraryCounts,
    pub sections: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LibraryCounts {
    pub total: u32,
    pub favorites: u32,
    pub videos: u32,
    pub live: u32,
    pub raw: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Cursor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ordinal: Option<i64>,
    pub id: i64,
    /// The date of the photo, or of its addition when the photos are sorted by that.
    pub instant: Option<f64>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SectionPage {
    pub seq: u64,
    pub sections: Vec<DateSection>,
    pub next: Option<Cursor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DateSection {
    pub key: Option<i32>,
    pub count: u32,
    pub start: Cursor,
    pub anchors: Vec<Cursor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TilePage {
    pub seq: u64,
    pub tiles: Vec<PhotoTile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoTile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate: Option<AssetKey>,
    pub id: i64,
    pub cursor: Cursor,
    pub preview: PreviewRef,
    pub playback: Option<PlaybackKind>,
    pub badges: u8,
    pub presence: Presence,
    pub selected: bool,
    pub member_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PreviewRef {
    pub key: AssetKey,
    pub cache_id: String,
    pub revision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoPosition {
    pub seq: u64,
    pub section: Option<i32>,
    pub index: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    deny_unknown_fields,
    rename_all = "camelCase"
)]
pub enum WindowDeltaReply {
    Unchanged {
        seq: u64,
    },
    Rows {
        seq: u64,
        tiles: Vec<PhotoTile>,
        removed: Vec<i64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        counts: Option<LibraryCounts>,
    },
    Layout {
        seq: u64,
    },
}
pub(crate) mod copy;
pub use copy::{CopyMode, CopyStatus, RawGap, RawGapPage, RawGapSearch};
mod photo;
pub use photo::*;
mod albums;
pub use albums::*;
mod search;
pub use search::*;
mod selection;
pub use selection::*;
mod transfers;
pub use transfers::*;
mod trash;
pub use trash::*;
mod organization;
pub use organization::*;
mod library;
pub use library::*;

use crate::{
    albums::{AlbumKey, AlbumPermissions},
    browser::GalleryDestinationKey,
    domain::{Provider, StoredAsset, TransferIntent, TransferPhase, TransferReceipt},
    session::SessionSnapshot,
};
fn bounded(limit: u32, max: u32) -> Result<()> {
    if (1..=max).contains(&limit) {
        Ok(())
    } else {
        Err(StoreError::Invalid)
    }
}
fn masks(tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<(u64, u64)> {
    if s.roster.is_empty() {
        Ok((s.current, s.full))
    } else {
        tx.access_masks(&s.roster)
    }
}
