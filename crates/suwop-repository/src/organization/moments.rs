use super::visible;
use crate::{ReadTx, Result};

/// How many photos of one day of the timeline are from a location cell.
#[derive(Debug, Clone, Copy)]
pub struct DatedPlace {
    pub day: i32,
    pub cell: i64,
    pub photos: u32,
}

impl ReadTx<'_> {
    /// Photos without a date or a location are not here.
    pub fn dated_places(&self, current: u64, open: bool) -> Result<Vec<DatedPlace>> {
        let sql = format!(
            "SELECT p.local_day,a.geo_cell,count(DISTINCT p.id)
             FROM asset a INDEXED BY asset_geo JOIN scope s ON s.id=a.scope_id
             JOIN photo p ON p.id=a.photo_id
             WHERE a.geo_cell IS NOT NULL AND p.local_day IS NOT NULL AND {}
             GROUP BY p.local_day,a.geo_cell",
            visible(current, open)
        );
        Ok(self
            .db
            .prepare_cached(&sql)?
            .query_map([], |r| {
                Ok(DatedPlace {
                    day: r.get(0)?,
                    cell: r.get(1)?,
                    photos: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}
