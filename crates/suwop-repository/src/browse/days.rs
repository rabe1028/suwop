use super::Browse;
use crate::Result;
use rusqlite::params_from_iter;

/// The photos of one day of the timeline.
#[derive(Debug, Clone, Copy)]
pub struct PhotoDay {
    pub day: i32,
    pub photos: u32,
    pub newest: i64,
}

impl Browse<'_> {
    /// Every day of an unfiltered window from the first one.
    pub fn days(&self) -> Result<Vec<PhotoDay>> {
        // The other columns come from the row that has the maximum.
        let sql = format!(
            "SELECT local_day,count(*),id,max(sort_instant) FROM photo
             WHERE {} AND sort_instant IS NOT NULL AND local_day IS NOT NULL
             GROUP BY local_day ORDER BY local_day",
            self.predicate
        );
        Ok(self
            .tx
            .db
            .prepare_cached(&sql)?
            .query_map(params_from_iter(&self.args), |r| {
                Ok(PhotoDay {
                    day: r.get(0)?,
                    photos: r.get(1)?,
                    newest: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}
