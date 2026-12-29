use super::{AlbumWindow, Browse, candidates};
use crate::Result;
use rusqlite::{params_from_iter, types::Value};
use std::collections::{BTreeMap, BTreeSet};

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

    /// The photos of this window as a condition on `photo`.
    fn population(&self) -> Result<(String, Vec<Value>)> {
        if self.criteria.album.is_none() && self.is_decided_by_sql() {
            return Ok((self.predicate.clone(), self.args.clone()));
        }
        let ids = serde_json::to_string(&self.visited()?)?;
        Ok((LISTED.into(), vec![Value::Text(ids)]))
    }

    fn visited(&self) -> Result<BTreeSet<i64>> {
        let mut ids = BTreeSet::new();
        self.visit(None, true, |_, seek| {
            ids.insert(seek.id);
            true
        })?;
        Ok(ids)
    }

    fn flags_column(&self) -> &'static str {
        if self.criteria.apple_ok {
            "flags"
        } else {
            "ungated_flags"
        }
    }

    /// How many photos share each combination of flags.
    pub fn flag_tally(&self) -> Result<Vec<(i64, u32)>> {
        if self.scanning {
            let mut tally = BTreeMap::new();
            for id in self.visited()? {
                let flags = self.projected(id)?.map_or(0, |photo| photo.flags);
                *tally.entry(flags).or_default() += 1;
            }
            return Ok(tally.into_iter().collect());
        }
        let (population, args) = self.population()?;
        let flags = self.flags_column();
        let mut stmt = self.tx.db.prepare_cached(&format!(
            "SELECT {flags},count(*) FROM photo WHERE {population} GROUP BY {flags}"
        ))?;
        let rows = stmt.query_map(params_from_iter(args), |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Counts all photos and each kind, and passes the dated ones from the newest.
    pub fn kinds(&self, mut dated: impl FnMut(i32, i64)) -> Result<Option<[u32; 5]>> {
        if self.criteria.album.is_some() || !self.is_decided_by_sql() {
            return Ok(None);
        }
        let flags = self.flags_column();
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

const LISTED: &str = "photo.id IN (SELECT value FROM json_each(?))";
