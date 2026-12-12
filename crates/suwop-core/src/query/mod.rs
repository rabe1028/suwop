mod changes;
mod gallery;
mod sections;
use crate::{
    browser::BrowserOptions,
    domain::{AssetKey, Presence},
    media::PlaybackKind,
};
use serde::{Deserialize, Serialize};
pub use suwop_catalog::{Catalog, StoreError};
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
    pub id: i64,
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
    },
    Layout {
        seq: u64,
    },
}
