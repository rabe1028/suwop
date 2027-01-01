//! Lists of albums, and the photos of one album in the order of their dates.
use super::{AlbumAccess, AlbumRow, Browse, Seek};
use crate::{ReadTx, Result, StoreError, assets, model::Provider};
use rusqlite::{Rows, params, params_from_iter, types::Value};
use std::fmt::Write;

pub(super) fn album_rows(mut rows: Rows<'_>, access: AlbumAccess) -> Result<Vec<AlbumRow>> {
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let bit = 1 << r.get::<_, u32>(8)?;
        let writable = r.get::<_, u8>(9)? == 0;
        out.push(AlbumRow {
            id: r.get(0)?,
            scope: r.get(1)?,
            ordinal: r.get(2)?,
            title: r.get(3)?,
            native: r.get(4)?,
            provider: assets::provider(r.get(5)?)?,
            name: r.get(6)?,
            permissions: r.get(7)?,
            readable: r.get(10)?,
            editable: writable && access.editable & bit != 0,
            full: writable && access.full & bit != 0,
            title_key: r.get(11)?,
            kind: r.get(12)?,
        });
    }
    Ok(out)
}

impl ReadTx<'_> {
    /// All libraries together. `after` holds the title key and the ID of the last row.
    pub fn albums_by_name(
        &self,
        open: bool,
        access: AlbumAccess,
        after: (&str, i64),
        limit: u32,
    ) -> Result<Vec<AlbumRow>> {
        let mut stmt = self.db.prepare_cached(
            "SELECT b.id,b.scope_id,b.ordinal,b.title,b.native_id,s.provider,s.name,
                 coalesce(json_extract(b.body,'$.permissions'),b.body),s.bit,t.access,
                 (t.access IN (0,1) AND (?5 & (1 << s.bit))<>0),b.title_key,b.kind
             FROM album b JOIN scope s ON b.scope_id=s.id JOIN album_scope t ON t.scope_id=s.id
             WHERE (?1 OR s.provider<>0) AND (b.title_key,b.id)>(?2,?3)
             ORDER BY b.title_key,b.id LIMIT ?4",
        )?;
        let rows = stmt.query(params![
            open,
            after.0,
            after.1,
            limit,
            access.readable.cast_signed()
        ])?;
        album_rows(rows, access)
    }

    /// Descriptions of the listed albums and folders, without their children and in no order.
    pub fn collections<T: serde::de::DeserializeOwned>(
        &self,
        provider: Provider,
        scope: &str,
        ids: &[&str],
    ) -> Result<Vec<T>> {
        let mut stmt = self.db.prepare_cached(
            "SELECT json_remove(c.value,'$.children')
             FROM scope s JOIN album_scope t ON t.scope_id=s.id, json_each(t.collections) c
             WHERE s.provider=? AND s.name=?
             AND json_extract(c.value,'$.key.albumID') IN (SELECT value FROM json_each(?))",
        )?;
        stmt.query_map(
            params![provider as u8, scope, serde_json::to_string(ids)?],
            |row| row.get::<_, String>(0),
        )?
        .map(|body| Ok(serde_json::from_str(&body?)?))
        .collect()
    }
}

impl Browse<'_> {
    /// Photos without a date always come last. Each photo appears once, with its first record.
    pub(super) fn dated_album(
        &self,
        id: i64,
        descending: bool,
        reverse: bool,
        from: Option<&Seek>,
        inclusive: bool,
        mut visit: impl FnMut(Option<i32>, Seek) -> bool,
    ) -> Result<()> {
        let order = if descending { "DESC" } else { "ASC" };
        let op = match (descending, inclusive) {
            (true, true) => "<=",
            (true, false) => "<",
            (false, true) => ">=",
            (false, false) => ">",
        };
        for dated in [!reverse, reverse] {
            if from.is_some_and(|seek| dated != seek.instant.is_some() && dated != reverse) {
                continue;
            }
            let mut args = self.args.clone();
            let mut filter = self.predicate.clone();
            let first = if dated {
                filter.push_str(" AND sort_instant IS NOT NULL");
                format!("sort_instant {order},")
            } else {
                filter.push_str(" AND sort_instant IS NULL");
                String::new()
            };
            match from.map(|seek| (seek.instant, seek.id)) {
                Some((Some(instant), id)) if dated => {
                    let _ = write!(filter, " AND (sort_instant,photo.id) {op} (?,?)");
                    args.extend([Value::Real(instant), Value::Integer(id)]);
                }
                Some((None, id)) if !dated => {
                    let _ = write!(filter, " AND photo.id {op} ?");
                    args.push(Value::Integer(id));
                }
                _ => {}
            }
            let sql = format!(
                "SELECT photo.id,min(m.ordinal),scope_mask,presence_class,local_day,sort_instant
                 FROM album_member m JOIN album b ON b.id=m.album_id
                 JOIN asset a ON a.native_id=m.native_id AND a.scope_id=b.scope_id
                 JOIN photo ON photo.id=a.photo_id
                 WHERE m.album_id={id} AND {filter} GROUP BY photo.id
                 ORDER BY {first}photo.id {order}"
            );
            let mut stmt = self.tx.db.prepare_cached(&sql)?;
            let mut rows = stmt.query(params_from_iter(args))?;
            while let Some(row) = rows.next()? {
                let id = row.get(0)?;
                if !self.shows(id, row.get(2)?, row.get(3)?, row.get(4)?)? {
                    continue;
                }
                let seek = Seek {
                    id,
                    ordinal: Some(row.get::<_, Option<i64>>(1)?.ok_or(StoreError::Storage)?),
                    instant: row.get(5)?,
                    ..Seek::default()
                };
                if !visit(None, seek) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
