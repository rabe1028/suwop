use crate::model::{ResourceRole, StoredAsset};
use chrono::{DateTime, Datelike, Utc};
use chrono_tz::Tz;

#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn day(s: f64, zone: Tz) -> Option<i64> {
    let date = DateTime::<Utc>::from_timestamp(s.floor() as i64, 0)?.with_timezone(&zone);
    Some(i64::from(date.year()) * 10000 + i64::from(date.month() * 100 + date.day()))
}
#[must_use]
pub fn earliest(known: Option<f64>, other: Option<f64>) -> Option<f64> {
    known.into_iter().chain(other).reduce(f64::min)
}
#[must_use]
pub fn media(a: &StoredAsset) -> (i64, i64) {
    let mut flags = i64::from(a.is_favorite) | (i64::from(!a.deletion_blockers.is_empty()) * 16);
    let mut counts = [0usize; 5];
    for r in &a.resources {
        counts[r.role as usize] += 1;
        flags |= match r.role {
            ResourceRole::Video => 2,
            ResourceRole::LiveVideo => 4,
            ResourceRole::RawImage => 8,
            _ => 0,
        };
    }
    let playback = match counts {
        [1, _, 0, 1, _] => 2,
        [_, _, 1, 0, _] => 1,
        _ => 0,
    };
    (flags, playback)
}
