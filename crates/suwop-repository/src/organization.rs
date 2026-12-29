use crate::operable::operable;
use crate::{ReadTx, Result, assets, model::StoredAsset};
use rusqlite::{params, params_from_iter, types::Value};
#[derive(Debug)]
pub enum Group {
    Place(i64),
    Duplicate(Vec<u8>),
    Day(i64, i64),
}
const VISIBLE: &str = concat!(
    operable!("a"),
    " AND NOT a.is_offline AND coalesce(a.immich_visibility,0)=0 AND ((1<<s.bit)&?1)<>0 AND (?2 OR s.provider<>0 OR EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk))"
);
impl ReadTx<'_> {
    pub fn places(
        &self,
        current: u64,
        open: bool,
        after: Option<i64>,
        limit: u32,
    ) -> Result<Vec<(i64, u32)>> {
        Ok(self.db.prepare_cached(&format!("SELECT geo_cell,count(*) FROM asset a INDEXED BY asset_geo JOIN scope s ON s.id=a.scope_id WHERE geo_cell > ?3 AND {VISIBLE} GROUP BY geo_cell ORDER BY geo_cell LIMIT ?4"))?.query_map(params![current.cast_signed(),open,after.unwrap_or(i64::MIN),limit],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }
    pub fn duplicates(
        &self,
        current: u64,
        open: bool,
        after: &[u8],
        limit: u32,
    ) -> Result<Vec<(Vec<u8>, u32)>> {
        Ok(self.db.prepare_cached(&format!("SELECT content_signature,count(*) FROM asset a INDEXED BY asset_signature JOIN scope s ON s.id=a.scope_id WHERE content_signature>?3 AND {VISIBLE} GROUP BY content_signature HAVING count(*)>1 ORDER BY content_signature LIMIT ?4"))?.query_map(params![current.cast_signed(),open,after,limit],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }
    pub fn day_count(&self, current: u64, open: bool, start: i64, end: i64) -> Result<u32> {
        Ok(self.db.prepare_cached(&format!("SELECT count(*) FROM asset a INDEXED BY asset_captured JOIN scope s ON s.id=a.scope_id WHERE captured_at>=?3 AND captured_at<?4 AND {VISIBLE}"))?.query_row(params![current.cast_signed(),open,start,end],|r|r.get(0))?)
    }
    pub fn records(
        &self,
        current: u64,
        open: bool,
        group: Group,
        after: i64,
        limit: u32,
    ) -> Result<Vec<(i64, StoredAsset)>> {
        let mut args = vec![
            Value::Integer(current.cast_signed()),
            Value::Integer(i64::from(open)),
            Value::Integer(after),
            Value::Integer(i64::from(limit)),
        ];
        let predicate = match group {
            Group::Place(cell) => {
                args.push(cell.into());
                "geo_cell=?5"
            }
            Group::Duplicate(signature) => {
                args.push(signature.into());
                "content_signature=?5"
            }
            Group::Day(start, end) => {
                args.extend([start.into(), end.into()]);
                "captured_at>=?5 AND captured_at<?6"
            }
        };
        self.db.prepare_cached(&format!("SELECT pk FROM asset a JOIN scope s ON s.id=a.scope_id WHERE {predicate} AND {VISIBLE} AND pk>?3 ORDER BY pk LIMIT ?4"))?.query_map(params_from_iter(args),|r|r.get(0))?.map(|r|{let pk=r?;Ok((pk,assets::load(self.db,pk)?))}).collect()
    }
}
