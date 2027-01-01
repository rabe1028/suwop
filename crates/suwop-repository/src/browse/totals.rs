use super::{AlbumWindow, Browse, candidates};
use crate::{
    Result, StoreError,
    search::{FIELDS, fields_with},
};
use rusqlite::{Row, params_from_iter, types::Value};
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
        if let Some(predicate) = &self.joined_text_predicate
            && criteria.unfiltered_except_terms()
            && criteria.terms.iter().all(|term| {
                term.has_text()
                    && term.days.is_empty()
                    && term.yearly.is_empty()
                    && term.flags == 0
                    && term.provider.is_none()
                    && term.albums.is_empty()
            })
        {
            // A flat text total can scan the text table and fetch only matching photos.
            let sql = format!(
                "SELECT count(*) FROM photo_text words
                 CROSS JOIN photo ON photo.id=words.photo_id WHERE {predicate}"
            );
            let mut stmt = self.tx.db.prepare_cached(&sql)?;
            return Ok(Some(
                stmt.query_row(params_from_iter(&self.args), |row| row.get(0))?,
            ));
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
    pub(super) fn population(&self) -> Result<(String, Vec<Value>)> {
        if let Some(settled) = &self.settled {
            return Ok((LISTED.into(), vec![Value::Text(settled.clone())]));
        }
        if self.criteria.album.is_none() && self.is_decided_by_sql() {
            return Ok((self.predicate.clone(), self.args.clone()));
        }
        let ids = serde_json::to_string(&self.visited()?)?;
        Ok((LISTED.into(), vec![Value::Text(ids)]))
    }

    /// Finds the photos once for many questions about them, unless every photo is meant.
    pub fn settled(mut self) -> Result<Self> {
        if !self.criteria.unfiltered() || self.scanning {
            let (population, args) = self.population()?;
            let sql = format!("SELECT json_group_array(id) FROM photo WHERE {population}");
            let mut stmt = self.tx.db.prepare_cached(&sql)?;
            self.settled = Some(stmt.query_row(params_from_iter(args), |row| row.get(0))?);
        }
        Ok(self)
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

    /// Reads the window once, and passes the dated photos from the newest.
    /// A running scan would have to put every photo together again, so it gets nothing.
    pub fn survey(&self, mut dated: impl FnMut(i32, i64)) -> Result<Option<Survey>> {
        if self.scanning {
            return Ok(None);
        }
        let words = self.criteria.terms.iter().filter(|term| term.has_text());
        let words = words.collect::<Vec<_>>();
        let (text, texts) = if words.is_empty() {
            ("", "")
        } else if self.criteria.apple_ok {
            (",words.text,words.contents", TEXTS)
        } else {
            (
                ",coalesce(words.ungated_text,words.text),
                 coalesce(words.ungated_contents,words.contents)",
                TEXTS,
            )
        };
        let (population, args) = if let Some(joined) = self
            .joined_text_predicate
            .as_ref()
            .filter(|_| self.settled.is_none())
        {
            (joined.clone(), self.args.clone())
        } else {
            self.population()?
        };
        let mut flags = BTreeMap::new();
        let mut fields = [0; FIELDS];
        let mut last_flags = 0;
        let mut run = 0;
        for part in [
            "sort_instant IS NOT NULL ORDER BY sort_instant DESC,id DESC",
            "sort_instant IS NULL",
        ] {
            let mut stmt = self.tx.db.prepare_cached(&format!(
                "SELECT local_day,id,{}{text} FROM photo{texts} WHERE {population} AND {part}",
                self.flags_column()
            ))?;
            let mut rows = stmt.query(params_from_iter(&args))?;
            while let Some(row) = rows.next()? {
                if let Some(day) = row.get(0)? {
                    dated(day, row.get(1)?);
                }
                let current = row.get(2)?;
                if current != last_flags {
                    if run != 0 {
                        *flags.entry(last_flags).or_default() += run;
                    }
                    last_flags = current;
                    run = 0;
                }
                run += 1;
                if !words.is_empty() {
                    let found = fields_with(&words, line(row, 3)?, line(row, 4)?);
                    for (count, found) in fields.iter_mut().zip(found) {
                        *count += u32::from(found);
                    }
                }
            }
        }
        if run != 0 {
            *flags.entry(last_flags).or_default() += run;
        }
        Ok(Some(Survey {
            flags: flags.into_iter().collect(),
            fields,
        }))
    }
}

fn line<'a>(row: &'a Row<'_>, column: usize) -> Result<&'a str> {
    let text = row.get_ref(column)?.as_str_or_null();
    Ok(text.map_err(|_| StoreError::Storage)?.unwrap_or_default())
}

const LISTED: &str = "photo.id IN (SELECT value FROM json_each(?))";
pub(super) const TEXTS: &str = " LEFT JOIN photo_text words ON words.photo_id=photo.id";

#[derive(Debug)]
pub struct Survey {
    pub flags: Vec<(i64, u32)>,
    /// How many photos have a searched word in each field, in the order of `TextField`.
    pub fields: [u32; FIELDS],
}
