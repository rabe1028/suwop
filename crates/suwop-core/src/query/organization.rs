mod map;
mod members;
mod moments;
mod people;
pub use map::PhotoMap;
pub use members::{AssetTile, AssetTiles, PinnedAlbum, PinnedAlbums};
pub use moments::{RecentDays, Trips};
pub use people::{People, PersonCursor, PersonSummary};

use super::{
    BrowserOptions, Grouping, PhotoTile, PreviewRef, ReadTx, Result, SessionSnapshot, StoreError,
    bounded, gallery, masks,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrganizationPlaces {
    pub after: Option<i64>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrganizationDuplicates {
    pub after: Option<String>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrganizationRecollections {
    pub reference: crate::organization::OrganizationDate,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrganizationRecords {
    pub group: RecordGroup,
    pub after: Option<i64>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RecordGroupSummary {
    pub group: RecordGroup,
    pub count: u32,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// The newest photo that the group shows.
    pub cover: Option<PreviewRef>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RecordEntry {
    pub ordinal: i64,
    pub member: crate::organization::OrganizationMember,
    pub preview: PreviewRef,
}
use crate::organization::OrganizationDate;
use std::collections::BTreeMap;
use suwop_repository::organization::Group;
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    deny_unknown_fields,
    rename_all = "camelCase"
)]
pub enum RecordGroup {
    Place {
        cell: i64,
    },
    Duplicate {
        signature: String,
    },
    Recollection(OrganizationDate),
    /// One square of a map with 2^level columns around the globe.
    MapCell {
        level: u8,
        row: u32,
        column: u32,
    },
    Nearby {
        latitude: f64,
        longitude: f64,
    },
    /// First and last day of the timeline as yyyymmdd.
    Days {
        first: i32,
        last: i32,
    },
    /// Copies that a reply of `AssetTiles` named.
    Assets {
        ids: Vec<i64>,
    },
}
impl RecordGroup {
    pub(super) fn resolve(&self) -> Result<Group> {
        Ok(match self {
            Self::Place { cell } => Group::Place(*cell),
            Self::Duplicate { signature } => Group::Duplicate(decode(signature)?),
            Self::Recollection(date) => {
                let (start, end) = day(date).ok_or(StoreError::Invalid)?;
                Group::Day(start, end)
            }
            Self::MapCell { level, row, column } => {
                Group::Area(map::cell(*level, *row, *column).ok_or(StoreError::Invalid)?)
            }
            Self::Nearby {
                latitude,
                longitude,
            } => Group::Area(map::around(*latitude, *longitude).ok_or(StoreError::Invalid)?),
            Self::Days { first, last } => Group::Dates(*first, *last),
            Self::Assets { ids } => {
                bounded(
                    u32::try_from(ids.len()).unwrap_or(u32::MAX),
                    members::KEY_LIMIT,
                )?;
                Group::Assets(ids.clone())
            }
        })
    }
}

fn covers(
    tx: &ReadTx<'_>,
    s: &SessionSnapshot,
    photos: impl IntoIterator<Item = i64>,
) -> Result<BTreeMap<i64, PreviewRef>> {
    let ids: Vec<_> = photos.into_iter().collect();
    Ok(
        gallery::browse(tx, s, &BrowserOptions::default(), Grouping::All)?
            .tiles(&ids)?
            .into_iter()
            .map(|tile| {
                let tile = PhotoTile::from(tile);
                (tile.id, tile.preview)
            })
            .collect(),
    )
}

/// The middle of a location cell.
fn coordinate(cell: i64) -> (f64, f64) {
    let cell = f64::from(i32::try_from(cell).unwrap_or_default());
    let latitude = (cell / 100_000.).round();
    (latitude / 100., (cell - latitude * 100_000.) / 100.)
}
fn decode(value: &str) -> Result<Vec<u8>> {
    if value.len() != 64 || !value.is_ascii() {
        return Err(StoreError::Invalid);
    }
    (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).map_err(|_| StoreError::Invalid))
        .collect()
}
fn day(date: &OrganizationDate) -> Option<(i64, i64)> {
    let zone = date.time_zone.parse::<chrono_tz::Tz>().ok()?;
    let d = chrono::NaiveDate::from_ymd_opt(date.year, date.month, date.day)?;
    let midnight = |d: chrono::NaiveDate| {
        d.and_hms_opt(0, 0, 0)?
            .and_local_timezone(zone)
            .earliest()
            .map(|t| t.timestamp())
    };
    Some((midnight(d)?, midnight(d.succ_opt()?)?))
}
impl OrganizationPlaces {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<RecordGroupSummary>> {
        bounded(self.limit, 100)?;
        let places = tx.places(masks(tx, s)?.0, s.apple_ok, self.after, self.limit)?;
        let covers = covers(tx, s, places.iter().filter_map(|(_, shown)| shown.cover))?;
        Ok(places
            .into_iter()
            .map(|(cell, shown)| {
                let (latitude, longitude) = coordinate(cell);
                RecordGroupSummary {
                    group: RecordGroup::Place { cell },
                    count: shown.photos,
                    latitude: Some(latitude),
                    longitude: Some(longitude),
                    cover: shown.cover.and_then(|photo| covers.get(&photo).cloned()),
                }
            })
            .collect())
    }
}
impl OrganizationDuplicates {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<RecordGroupSummary>> {
        bounded(self.limit, 100)?;
        let after = self
            .after
            .as_deref()
            .map(decode)
            .transpose()?
            .unwrap_or_default();
        let groups = tx.duplicates(masks(tx, s)?.0, s.apple_ok, &after, self.limit)?;
        let covers = covers(tx, s, groups.iter().filter_map(|group| group.cover))?;
        Ok(groups
            .into_iter()
            .map(|group| RecordGroupSummary {
                group: RecordGroup::Duplicate {
                    signature: crate::domain::hex(&group.signature),
                },
                count: group.copies,
                latitude: None,
                longitude: None,
                cover: group.cover.and_then(|photo| covers.get(&photo).cloned()),
            })
            .collect())
    }
}
impl OrganizationRecollections {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<RecordGroupSummary>> {
        self.reference.validate().map_err(|_| StoreError::Invalid)?;
        let current = masks(tx, s)?.0;
        let mut result = vec![];
        for year in (1..self.reference.year).rev() {
            let date = OrganizationDate {
                year,
                ..self.reference.clone()
            };
            let Some((start, end)) = day(&date) else {
                continue;
            };
            let shown = tx.day(current, s.apple_ok, start, end)?;
            if shown.photos > 0 {
                let cover = covers(tx, s, shown.cover)?.into_values().next();
                result.push(RecordGroupSummary {
                    group: RecordGroup::Recollection(date),
                    count: shown.photos,
                    latitude: None,
                    longitude: None,
                    cover,
                });
            }
            if result.len() == 100 {
                break;
            }
        }
        Ok(result)
    }
}
impl OrganizationRecords {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<RecordEntry>> {
        bounded(self.limit, 100)?;
        Ok(tx
            .records(
                masks(tx, s)?.0,
                s.apple_ok,
                &self.group.resolve()?,
                self.after.unwrap_or_default(),
                self.limit,
            )?
            .into_iter()
            .map(|(ordinal, a)| RecordEntry {
                ordinal,
                member: (&a).into(),
                preview: PreviewRef::new(a.key, a.revision),
            })
            .collect())
    }
}
