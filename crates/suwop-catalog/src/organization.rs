mod map;
mod moments;
mod people;

pub use map::{MapCluster, MapGrid};
pub use moments::DatedPlace;
pub use people::{PersonPlace, ShownPerson};

use crate::{
    ReadTx, Result, assets,
    browse::AlbumAccess,
    model::{AssetKey, Provider, StoredAsset},
};
use rusqlite::{OptionalExtension, params, params_from_iter, types::Value};

/// Members of a set of photos that the window filters cannot describe.
#[derive(Debug, Clone)]
pub enum Group {
    Place(i64),
    Duplicate(Vec<u8>),
    Day(i64, i64),
    /// First and last day of the timeline as yyyymmdd.
    Dates(i32, i32),
    Area(Area),
    Assets(Vec<i64>),
}

/// The south and west edges belong to the area. It crosses the date line if `west > east`.
#[derive(Debug, Clone, Copy)]
pub struct Area {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

/// How many photos a group shows and the newest of them.
#[derive(Debug, Clone, Copy)]
pub struct Shown {
    pub photos: u32,
    pub cover: Option<i64>,
}

/// Counts copies, since one unified photo already holds every copy of the group.
#[derive(Debug, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub signature: Vec<u8>,
    pub copies: u32,
    pub cover: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumPresence {
    Listed,
    Unknown,
    Gone,
}

const LONGITUDE: &str = "(CASE WHEN a.longitude>=180 THEN a.longitude-360 ELSE a.longitude END)";

fn visible(current: u64, open: bool) -> String {
    format!(
        "a.eligible AND NOT a.is_offline AND a.operate_blocks=0 AND NOT a.duplicate_in_scan
         AND coalesce(a.immich_visibility,0)=0 AND ((1<<s.bit)&{})<>0
         AND ({} OR s.provider<>0 OR EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk))",
        current.cast_signed(),
        u8::from(open),
    )
}

/// Cells hold whole rows of latitude, so only the latitude narrows the index.
#[allow(clippy::cast_possible_truncation)]
fn cell_rows(south: f64, north: f64) -> [Value; 2] {
    let row = |latitude: f64| (latitude * 100.) as i64;
    [
        ((row(south) - 1) * 100_000 - 18_000).into(),
        ((row(north) + 1) * 100_000 + 18_000).into(),
    ]
}

impl Group {
    fn assets(&self, args: &mut Vec<Value>) -> String {
        match self {
            Self::Place(cell) => {
                args.push((*cell).into());
                "a.geo_cell=?".into()
            }
            Self::Duplicate(signature) => {
                args.push(signature.clone().into());
                "a.content_signature=?".into()
            }
            Self::Day(start, end) => {
                args.extend([(*start).into(), (*end).into()]);
                "a.captured_at>=? AND a.captured_at<?".into()
            }
            Self::Dates(first, last) => {
                args.extend([i64::from(*first).into(), i64::from(*last).into()]);
                "a.photo_id IN (SELECT id FROM photo WHERE local_day BETWEEN ? AND ?)".into()
            }
            Self::Area(area) => {
                args.extend(cell_rows(area.south, area.north));
                args.extend([area.south, area.north, area.west, area.east].map(Value::Real));
                let joined = if area.west > area.east { "OR" } else { "AND" };
                format!(
                    "a.geo_cell BETWEEN ? AND ? AND a.latitude>=? AND a.latitude<?
                     AND ({LONGITUDE}>=? {joined} {LONGITUDE}<?)"
                )
            }
            Self::Assets(ids) => {
                let ids = ids.iter().map(i64::to_string).collect::<Vec<_>>();
                format!("a.pk IN ({})", ids.join(","))
            }
        }
    }

    /// A condition on `photo` that follows the other conditions and arguments of a window.
    pub(crate) fn photos(&self, current: u64, open: bool, args: &mut Vec<Value>) -> String {
        if let Self::Dates(first, last) = self {
            args.extend([i64::from(*first).into(), i64::from(*last).into()]);
            return " AND photo.local_day BETWEEN ? AND ?".into();
        }
        format!(
            " AND photo.id IN (SELECT a.photo_id FROM asset a JOIN scope s ON s.id=a.scope_id
             WHERE {} AND {})",
            self.assets(args),
            visible(current, open)
        )
    }
}

impl ReadTx<'_> {
    pub fn places(
        &self,
        current: u64,
        open: bool,
        after: Option<i64>,
        limit: u32,
    ) -> Result<Vec<(i64, Shown)>> {
        // The other columns come from the row that has the maximum.
        let sql = format!(
            "SELECT geo_cell,count(DISTINCT photo_id),photo_id,max(captured_at)
             FROM asset a INDEXED BY asset_geo JOIN scope s ON s.id=a.scope_id
             WHERE geo_cell>? AND {} GROUP BY geo_cell ORDER BY geo_cell LIMIT ?",
            visible(current, open)
        );
        Ok(self
            .db
            .prepare_cached(&sql)?
            .query_map(params![after.unwrap_or(i64::MIN), limit], |r| {
                let shown = Shown {
                    photos: r.get(1)?,
                    cover: r.get(2)?,
                };
                Ok((r.get(0)?, shown))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn duplicates(
        &self,
        current: u64,
        open: bool,
        after: &[u8],
        limit: u32,
    ) -> Result<Vec<DuplicateGroup>> {
        let sql = format!(
            "SELECT content_signature,count(*),max(photo_id)
             FROM asset a INDEXED BY asset_signature JOIN scope s ON s.id=a.scope_id
             WHERE content_signature>? AND {}
             GROUP BY content_signature HAVING count(*)>1 ORDER BY content_signature LIMIT ?",
            visible(current, open)
        );
        Ok(self
            .db
            .prepare_cached(&sql)?
            .query_map(params![after, limit], |r| {
                Ok(DuplicateGroup {
                    signature: r.get(0)?,
                    copies: r.get(1)?,
                    cover: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn day(&self, current: u64, open: bool, start: i64, end: i64) -> Result<Shown> {
        let sql = format!(
            "SELECT count(DISTINCT photo_id),photo_id,max(captured_at)
             FROM asset a INDEXED BY asset_captured JOIN scope s ON s.id=a.scope_id
             WHERE captured_at>=? AND captured_at<? AND {}",
            visible(current, open)
        );
        Ok(self
            .db
            .prepare_cached(&sql)?
            .query_row(params![start, end], |r| {
                Ok(Shown {
                    photos: r.get(0)?,
                    cover: r.get(1)?,
                })
            })?)
    }

    pub fn records(
        &self,
        current: u64,
        open: bool,
        group: &Group,
        after: i64,
        limit: u32,
    ) -> Result<Vec<(i64, StoredAsset)>> {
        let mut args = vec![];
        let sql = format!(
            "SELECT pk FROM asset a JOIN scope s ON s.id=a.scope_id
             WHERE {} AND {} AND pk>? ORDER BY pk LIMIT ?",
            group.assets(&mut args),
            visible(current, open)
        );
        args.extend([after.into(), i64::from(limit).into()]);
        self.db
            .prepare_cached(&sql)?
            .query_map(params_from_iter(args), |r| r.get(0))?
            .map(|pk| {
                let pk = pk?;
                Ok((pk, assets::load(self.db, pk)?))
            })
            .collect()
    }

    /// The photo and the copy that this key names, if a group could show it now.
    pub fn shown_asset(
        &self,
        current: u64,
        open: bool,
        key: &AssetKey,
    ) -> Result<Option<(i64, i64)>> {
        let sql = format!(
            "SELECT a.photo_id,a.pk FROM scope s JOIN asset a ON a.scope_id=s.id
             WHERE s.provider=? AND s.name=? AND a.native_id=? AND a.photo_id IS NOT NULL AND {}",
            visible(current, open)
        );
        Ok(self
            .db
            .prepare_cached(&sql)?
            .query_row(params![key.provider as u8, key.scope, key.asset_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?)
    }

    /// Only a complete listing of its library proves that an album was deleted.
    pub fn album_presence(
        &self,
        access: AlbumAccess,
        provider: Provider,
        scope: &str,
        native: &str,
    ) -> Result<AlbumPresence> {
        let row: Option<(u32, u8, bool)> = self
            .db
            .prepare_cached(
                "SELECT s.bit,t.access,
                        EXISTS(SELECT 1 FROM album b WHERE b.scope_id=s.id AND b.native_id=?3)
                 FROM scope s JOIN album_scope t ON t.scope_id=s.id WHERE s.provider=?1 AND s.name=?2",
            )?
            .query_row(params![provider as u8, scope, native], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        Ok(match row {
            Some((_, _, true)) => AlbumPresence::Listed,
            Some((bit, 0, false)) if access.full & (1 << bit) != 0 => AlbumPresence::Gone,
            _ => AlbumPresence::Unknown,
        })
    }
}
