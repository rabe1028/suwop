use super::{ReadTx, Result, SessionSnapshot, StoreError, bounded, masks};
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
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RecordEntry {
    pub ordinal: i64,
    pub member: crate::organization::OrganizationMember,
}
use crate::organization::OrganizationDate;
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
    Place { cell: i64 },
    Duplicate { signature: String },
    Recollection(OrganizationDate),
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
        Ok(tx
            .places(masks(tx, s)?.0, s.apple_ok, self.after, self.limit)?
            .into_iter()
            .map(|(cell, count)| {
                let n = f64::from(i32::try_from(cell).unwrap_or_default());
                let x = (n / 100_000.).round();
                RecordGroupSummary {
                    group: RecordGroup::Place { cell },
                    count,
                    latitude: Some(x / 100.),
                    longitude: Some((n - x * 100_000.) / 100.),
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
        Ok(tx
            .duplicates(masks(tx, s)?.0, s.apple_ok, &after, self.limit)?
            .into_iter()
            .map(|(sig, count)| RecordGroupSummary {
                group: RecordGroup::Duplicate {
                    signature: crate::domain::hex(&sig),
                },
                count,
                latitude: None,
                longitude: None,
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
            let count = tx.day_count(current, s.apple_ok, start, end)?;
            if count > 0 {
                result.push(RecordGroupSummary {
                    group: RecordGroup::Recollection(date),
                    count,
                    latitude: None,
                    longitude: None,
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
        let group = match &self.group {
            RecordGroup::Place { cell } => Group::Place(*cell),
            RecordGroup::Duplicate { signature } => Group::Duplicate(decode(signature)?),
            RecordGroup::Recollection(date) => {
                let (start, end) = day(date).ok_or(StoreError::Invalid)?;
                Group::Day(start, end)
            }
        };
        Ok(tx
            .records(
                masks(tx, s)?.0,
                s.apple_ok,
                group,
                self.after.unwrap_or_default(),
                self.limit,
            )?
            .into_iter()
            .map(|(ordinal, a)| RecordEntry {
                ordinal,
                member: (&a).into(),
            })
            .collect())
    }
}
