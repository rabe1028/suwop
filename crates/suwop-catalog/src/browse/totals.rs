use super::{AlbumWindow, Browse, candidates};
use crate::Result;
use rusqlite::params_from_iter;

/// Nothing here can answer while only a check of each row tells which photos match.
impl Browse<'_> {
    fn is_decided_by_sql(&self) -> bool {
        !self.scanning && self.criteria.allowed.is_none()
    }

    /// The number of tiles in a window without sections. An album offers each copy of a photo.
    pub fn flat_total(&self) -> Result<Option<u32>> {
        let criteria = &self.criteria;
        if criteria.divisor != 0 || !self.is_decided_by_sql() {
            return Ok(None);
        }
        if criteria.unfiltered() {
            return Ok(Some(self.counts()?[0]));
        }
        let source = match criteria.album {
            None => "photo NOT INDEXED WHERE 1".to_owned(),
            Some(AlbumWindow::Candidates { album, scope }) => format!(
                "asset a INDEXED BY asset_scope CROSS JOIN photo ON photo.id=a.photo_id WHERE {}",
                candidates(album, scope)
            ),
            Some(AlbumWindow::Empty | AlbumWindow::Members(_)) => return Ok(None),
        };
        let sql = format!("SELECT count(*) FROM {source} AND {}", self.predicate);
        let mut stmt = self.tx.db.prepare_cached(&sql)?;
        Ok(Some(
            stmt.query_row(params_from_iter(&self.args), |row| row.get(0))?,
        ))
    }

    /// Counts all photos and each kind, and passes the dated ones from the newest.
    pub fn kinds(&self, mut dated: impl FnMut(i32, i64)) -> Result<Option<[u32; 5]>> {
        if self.criteria.album.is_some() || !self.is_decided_by_sql() {
            return Ok(None);
        }
        let flags = if self.criteria.apple_ok {
            "flags"
        } else {
            "ungated_flags"
        };
        let mut counts = [0; 5];
        for part in [
            "sort_instant IS NOT NULL ORDER BY sort_instant DESC,id DESC",
            "sort_instant IS NULL",
        ] {
            let sql = format!(
                "SELECT local_day,id,{flags} FROM photo WHERE {} AND {part}",
                self.predicate
            );
            let mut stmt = self.tx.db.prepare_cached(&sql)?;
            let mut rows = stmt.query(params_from_iter(&self.args))?;
            while let Some(row) = rows.next()? {
                if let Some(day) = row.get(0)? {
                    dated(day, row.get(1)?);
                }
                let flags: i64 = row.get(2)?;
                counts[0] += 1;
                for (count, bit) in counts[1..].iter_mut().zip([1, 2, 4, 8]) {
                    *count += u32::from(flags & bit != 0);
                }
            }
        }
        Ok(Some(counts))
    }
}
