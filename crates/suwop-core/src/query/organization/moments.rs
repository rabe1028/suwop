use super::{
    super::{
        BrowserOptions, DateSections, Grouping, ReadTx, Result, SessionSnapshot, bounded, gallery,
        masks,
    },
    RecordGroup, RecordGroupSummary, coordinate, covers,
};
use crate::trips::{DayPlace, trips};
use chrono::{Datelike, NaiveDate};
use suwop_repository::browse::PhotoDay;

/// The latest days of the timeline that have photos.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RecentDays {
    pub limit: u32,
}

/// Runs of days away from home, from the latest one. The rules are in `trips`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Trips {
    pub limit: u32,
}

fn date(day: i32) -> Option<NaiveDate> {
    let part = |value: i32| u32::try_from(value % 100).ok();
    NaiveDate::from_ymd_opt(day / 10_000, part(day / 100)?, part(day)?)
}

fn local_day(date: NaiveDate) -> i32 {
    date.year() * 10_000 + (date.month() * 100 + date.day()).cast_signed()
}

impl RecentDays {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        seq: u64,
    ) -> Result<Vec<RecordGroupSummary>> {
        bounded(self.limit, 60)?;
        let sections = DateSections {
            spec: BrowserOptions::default(),
            grouping: Grouping::Days,
            after: None,
            limit: self.limit,
        }
        .read(tx, s, seq)?
        .sections;
        let covers = covers(tx, s, sections.iter().map(|section| section.start.id))?;
        Ok(sections
            .into_iter()
            .filter_map(|section| {
                let day = section.key?;
                Some(RecordGroupSummary {
                    group: RecordGroup::Days {
                        first: day,
                        last: day,
                    },
                    count: section.count,
                    latitude: None,
                    longitude: None,
                    cover: covers.get(&section.start.id).cloned(),
                })
            })
            .collect())
    }
}

impl Trips {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<RecordGroupSummary>> {
        bounded(self.limit, 100)?;
        let places: Vec<_> = tx
            .dated_places(masks(tx, s)?.0, s.apple_ok)?
            .into_iter()
            .filter_map(|place| {
                let (latitude, longitude) = coordinate(place.cell);
                Some(DayPlace {
                    day: date(place.day)?,
                    latitude,
                    longitude,
                    photos: place.photos,
                })
            })
            .collect();
        let mut found = trips(&places);
        found.truncate(self.limit as usize);
        if found.is_empty() {
            return Ok(vec![]);
        }
        let days = gallery::browse(tx, s, &BrowserOptions::default(), Grouping::All)?.days()?;
        let shown: Vec<_> = found
            .iter()
            .map(|trip| within(&days, local_day(trip.first), local_day(trip.last)))
            .collect();
        let covers = covers(
            tx,
            s,
            shown.iter().filter_map(|days| Some(days.last()?.newest)),
        )?;
        Ok(found
            .iter()
            .zip(shown)
            .filter_map(|(trip, days)| {
                Some(RecordGroupSummary {
                    group: RecordGroup::Days {
                        first: local_day(trip.first),
                        last: local_day(trip.last),
                    },
                    count: days.iter().map(|day| day.photos).sum(),
                    latitude: Some(trip.latitude),
                    longitude: Some(trip.longitude),
                    cover: covers.get(&days.last()?.newest).cloned(),
                })
            })
            .collect())
    }
}

fn within(days: &[PhotoDay], first: i32, last: i32) -> &[PhotoDay] {
    let start = days.partition_point(|day| day.day < first);
    let end = days.partition_point(|day| day.day <= last);
    &days[start..end]
}
