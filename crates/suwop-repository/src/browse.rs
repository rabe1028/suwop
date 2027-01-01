mod common;
mod days;
mod names;
mod nearest;
mod totals;
pub use common::{CommonAlbum, CommonFacet};
pub use totals::Survey;

pub use days::PhotoDay;

use crate::operable::operable;
use crate::{
    PresenceClass, ReadTx, Result, ScopeFlags, StoreError, WriteTx, assets,
    choice::Choice,
    materialize::zone,
    model::{AssetKey, Presence, Provider},
    organization::Group,
    presence,
    search::{self, Columns, Term},
};
use rusqlite::{OptionalExtension, params_from_iter, types::Value};
use std::fmt::Write;
use suwop_domain::timeline::day;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    #[default]
    Taken,
    /// The time of addition then also dates the sections. Unknown times come last.
    Added,
    Name,
}

#[derive(Debug, Default)]
pub struct Criteria {
    pub album: Option<AlbumWindow>,
    pub apple_ok: bool,
    pub current: u64,
    pub full: u64,
    pub descending: bool,
    pub order: Order,
    /// Newest first or not, instead of the order of the album.
    pub album_newest_first: Option<bool>,
    pub divisor: i32,
    pub require: u8,
    pub exclude: u8,
    pub provider: Option<Provider>,
    pub destination: Option<(Provider, String)>,
    pub terms: Vec<Term>,
    pub choices: Vec<Choice>,
    pub allowed: Option<Vec<Presence>>,
    pub group: Option<Group>,
}

impl Criteria {
    fn unfiltered(&self) -> bool {
        self.terms.is_empty() && self.unfiltered_except_terms()
    }

    fn unfiltered_except_terms(&self) -> bool {
        self.album.is_none()
            && self.require == 0
            && self.exclude == 0
            && self.provider.is_none()
            && self.destination.is_none()
            && self.choices.is_empty()
            && self.allowed.is_none()
            && self.group.is_none()
    }

    fn by_name(&self) -> bool {
        self.order == Order::Name
    }

    /// The column that orders and dates a window, unless it goes by name.
    fn instant(&self) -> &'static str {
        match (self.order, self.apple_ok) {
            (Order::Taken | Order::Name, _) => "sort_instant",
            (Order::Added, true) => "added",
            (Order::Added, false) => "ungated_added",
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Seek {
    pub ordinal: Option<i64>,
    pub instant: Option<f64>,
    pub name: Option<String>,
    pub id: i64,
}

#[derive(Debug)]
pub struct Tile {
    pub candidate: Option<AssetKey>,
    pub key: AssetKey,
    pub revision: String,
    pub cursor: Seek,
    pub badges: u8,
    pub presence: Presence,
    pub selected: bool,
    pub playback: u8,
    pub members: u32,
}

impl crate::Catalog {
    /// Days begin at midnight in this zone. One commit dates every photo, so readers
    /// keep the previous days until all of the new ones are there.
    /// A zone the device knows but this build does not leaves the days as they are.
    pub fn set_timeline_zone(&self, zone: &str) -> std::result::Result<(), crate::CommitError> {
        let current = self.read(|tx| tx.kv::<String>(crate::materialize::ZONE))?;
        let zone = match zone.parse::<chrono_tz::Tz>() {
            Ok(zone) => zone,
            Err(_) if current.is_some() => return Ok(()),
            Err(_) => chrono_tz::UTC,
        };
        if current.is_none_or(|current| current.value != zone.name()) {
            self.write(|tx| tx.date_photos(zone))?;
        }
        Ok(())
    }
}
impl WriteTx<'_> {
    pub fn set_description(&mut self, key: &AssetKey, text: Option<&str>) -> Result<()> {
        let pk = assets::lookup(self.db, key)?.ok_or(StoreError::Stale)?;
        self.touch_old(pk)?;
        if let Some(text) = text {
            self.db.execute(
                "INSERT OR REPLACE INTO app_description SELECT analysis_id,scope_id,?
                 FROM asset WHERE pk=? AND analysis_id IS NOT NULL",
                params![text, pk],
            )?;
        } else {
            self.db.execute(
                "DELETE FROM app_description WHERE asset=(SELECT analysis_id FROM asset WHERE pk=?)",
                [pk],
            )?;
        }
        Ok(())
    }
}

fn classify(code: u8, mask: i64, flags: &ScopeFlags) -> Result<Presence> {
    use PresenceClass::{
        AmazonConsistent, AmazonMixed, AmazonOnly, AppleComplete, AppleSolo, ImmichComplete,
        ImmichSolo, Merged, MultiScope, MultiScopeConsistent, Offline, Pair, PairConsistent,
    };
    let class = [
        Offline,
        Merged,
        MultiScope,
        MultiScopeConsistent,
        AmazonOnly,
        AmazonMixed,
        AmazonConsistent,
        Pair,
        PairConsistent,
        AppleSolo,
        AppleComplete,
        ImmichSolo,
        ImmichComplete,
    ]
    .get(usize::from(code))
    .copied()
    .ok_or(StoreError::Storage)?;
    Ok(presence(class, mask.cast_unsigned(), flags))
}

#[derive(Debug)]
pub struct Browse<'a> {
    tx: &'a ReadTx<'a>,
    criteria: Criteria,
    flags: ScopeFlags,
    predicate: String,
    joined_text_predicate: Option<String>,
    args: Vec<Value>,
    scanning: bool,
    /// The ids of the photos, once they are known.
    settled: Option<String>,
    witnessed: std::cell::OnceCell<bool>,
}
impl ReadTx<'_> {
    pub fn access_masks(
        &self,
        roster: &[(Provider, String, crate::model::ScanAccess)],
    ) -> Result<(u64, u64)> {
        use crate::model::ScanAccess;
        let mut stmt = self
            .db
            .prepare_cached("SELECT bit FROM scope WHERE provider=? AND name=?")?;
        let (mut current, mut full) = (0, 0);
        for (p, name, access) in roster {
            if *access == ScanAccess::Unavailable {
                continue;
            }
            if let Some(bit) = stmt
                .query_row(rusqlite::params![*p as u8, name], |r| r.get::<_, u32>(0))
                .optional()?
            {
                current |= 1u64 << bit;
                if *access == ScanAccess::Full {
                    full |= 1u64 << bit;
                }
            }
        }
        Ok((current, full))
    }

    pub fn browse(&self, criteria: Criteria) -> Result<Browse<'_>> {
        let flags = self.scope_flags(criteria.current, criteria.full)?;
        let mut predicate = if criteria.apple_ok {
            "1".to_owned()
        } else {
            "ungated_members>0".to_owned()
        };
        let field = if criteria.apple_ok {
            "flags"
        } else {
            "ungated_flags"
        };
        for (bits, op) in [(criteria.require, "<>"), (criteria.exclude, "=")] {
            if bits != 0 {
                let _ = write!(predicate, " AND ({field}&{bits}){op}0");
            }
        }
        let mut args = vec![];
        if let Some(p) = criteria.provider {
            let mask = if !criteria.apple_ok && p == Provider::Apple {
                0
            } else {
                flags.providers[p as usize]
            };
            let _ = write!(predicate, " AND (scope_mask&{mask})<>0");
        }
        if let Some((p, name)) = &criteria.destination {
            let mask = if !criteria.apple_ok && *p == Provider::Apple {
                0
            } else {
                self.db
                    .query_row(
                        "SELECT 1<<bit FROM scope WHERE provider=? AND name=?",
                        rusqlite::params![*p as u8, name],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                    .unwrap_or(0)
            };
            let _ = write!(predicate, " AND (scope_mask&{mask})<>0");
        }
        let columns = Columns {
            open: criteria.apple_ok,
            scopes: &flags,
        };
        for choice in &criteria.choices {
            let _ = write!(predicate, " AND {}", choice.predicate(criteria.apple_ok));
        }
        let (photo, texts) = search::predicates(&criteria.terms, &columns, &mut args);
        predicate.push_str(&photo);
        let mut joined_text_predicate = None;
        if !texts.is_empty() {
            if criteria.album.is_none() && criteria.allowed.is_none() {
                // A survey already joins the text row. Keep EXISTS semantics if it is missing.
                joined_text_predicate =
                    Some(format!("{predicate} AND words.photo_id IS NOT NULL{texts}"));
            }
            let _ = write!(
                predicate,
                " AND EXISTS(SELECT 1 FROM photo_text WHERE photo_id=photo.id{texts})"
            );
        }
        let scanning=!criteria.apple_ok && self.db.query_row("SELECT EXISTS(SELECT 1 FROM scan_seen x JOIN scope s ON s.id=x.scope_id WHERE s.provider=0)",[],|r|r.get::<_,bool>(0))?;
        if scanning
            && self.fresh_apple_scan
            && criteria.unfiltered()
            && criteria.order == Order::Taken
        {
            // Seeking past a page must not probe scan_seen for every skipped row.
            // Tiles and detail still check their exact preview independently.
            predicate.clear();
            predicate.push('1');
        } else if scanning {
            predicate = format!(
                "(({predicate}) OR EXISTS(SELECT 1 FROM asset seen JOIN scan_seen x ON x.scope_id=seen.scope_id AND x.asset_pk=seen.pk JOIN scope ss ON ss.id=seen.scope_id WHERE seen.photo_id=photo.id AND seen.eligible AND ss.provider=0))"
            );
        }
        if let Some(group) = &criteria.group {
            let group = group.photos(criteria.current, criteria.apple_ok, &mut args);
            predicate.push_str(&group);
            if let Some(joined) = &mut joined_text_predicate {
                joined.push_str(&group);
            }
        }
        Ok(Browse {
            scanning,
            settled: None,
            witnessed: std::cell::OnceCell::new(),
            tx: self,
            criteria,
            flags,
            predicate,
            joined_text_predicate,
            args,
        })
    }
}
impl Browse<'_> {
    /// Only the complete, unfiltered timeline has exactly the `photo_stat`
    /// population. A growing initial scan can use these aggregates only if
    /// this snapshot proves every Apple row has been seen. This never changes
    /// authority for tiles, previews or detail queries.
    #[must_use]
    pub fn whole_timeline(&self) -> bool {
        let c = &self.criteria;
        c.divisor == 0
            && c.order == Order::Taken
            && c.unfiltered()
            && (c.apple_ok || (self.scanning && *self.witnessed.get_or_init(|| {
                if self.tx.fresh_apple_scan { return true; }
                self.tx.db.query_row(
                    "SELECT NOT EXISTS(SELECT 1 FROM scope s CROSS JOIN asset a INDEXED BY asset_scope
                       WHERE s.provider=0 AND a.scope_id=s.id AND NOT EXISTS(
                         SELECT 1 FROM scan_seen x WHERE x.scope_id=a.scope_id AND x.asset_pk=a.pk))",
                    [], |row| row.get(0),
                ).unwrap_or(false)
            })))
    }

    /// Seek from the previous anchor, skipping at most 4095 index entries.
    /// Undated photos always follow dated photos, including in oldest order.
    pub fn timeline_anchors(&self) -> Result<(u32, Vec<Seek>)> {
        if !self.whole_timeline() {
            return Err(StoreError::Invalid);
        }
        let count = self.counts()?[0];
        let undated: u32 = self.tx.db.query_row(
            "SELECT count(*) FROM photo INDEXED BY photo_undated WHERE sort_instant IS NULL",
            [],
            |row| row.get(0),
        )?;
        let dated = count.checked_sub(undated).ok_or(StoreError::Storage)?;
        let (order, op) = if self.criteria.descending {
            ("DESC", "<")
        } else {
            ("ASC", ">")
        };
        let mut anchors: Vec<Seek> = vec![];
        for index in (0..count).step_by(4096) {
            let mut params = vec![];
            let (columns, filter, offset) = if index < dated {
                let filter = if let Some(last) = anchors.last() {
                    params.push(Value::Real(last.instant.ok_or(StoreError::Storage)?));
                    params.push(Value::Integer(last.id));
                    format!(" AND (sort_instant,id) {op} (?,?)")
                } else {
                    String::new()
                };
                (
                    format!("sort_instant {order},id"),
                    format!("sort_instant IS NOT NULL{filter}"),
                    index.min(4095),
                )
            } else if let Some(last) = anchors.last().filter(|v| v.instant.is_none()) {
                params.push(Value::Integer(last.id));
                (
                    "id".to_owned(),
                    format!("sort_instant IS NULL AND id {op} ?"),
                    4095,
                )
            } else {
                (
                    "id".to_owned(),
                    "sort_instant IS NULL".to_owned(),
                    index - dated,
                )
            };
            params.push(Value::Integer(i64::from(offset)));
            let sql = format!(
                "SELECT id,sort_instant FROM photo WHERE {filter}
                ORDER BY {columns} {order} LIMIT 1 OFFSET ?"
            );
            anchors.push(self.tx.db.prepare_cached(&sql)?.query_row(
                params_from_iter(params),
                |r| {
                    Ok(Seek {
                        id: r.get(0)?,
                        instant: r.get(1)?,
                        ..Seek::default()
                    })
                },
            )?);
        }
        Ok((count, anchors))
    }

    /// None where a walk has to look for the photo.
    pub fn timeline_position(&self, id: i64) -> Result<Option<(Seek, u32)>> {
        if !self.whole_timeline() {
            return Ok(None);
        }
        let instant: Option<f64> = self
            .tx
            .db
            .prepare_cached("SELECT sort_instant FROM photo WHERE id=?")?
            .query_row([id], |row| row.get(0))?;
        let Some(instant) = instant else {
            return Ok(None);
        };
        let earlier = if self.criteria.descending { ">" } else { "<" };
        let index = self
            .tx
            .db
            .prepare_cached(&format!(
                "SELECT count(*) FROM photo WHERE sort_instant IS NOT NULL
                 AND (sort_instant,id) {earlier} (?,?)"
            ))?
            .query_row(params![instant, id], |row| row.get(0))?;
        let seek = Seek {
            id,
            instant: Some(instant),
            ..Seek::default()
        };
        Ok(Some((seek, index)))
    }

    pub fn counts(&self) -> Result<[u32; 5]> {
        let project = self.scanning && !self.whole_timeline();
        let mut counts: [u32; 5] = self.tx.db.query_row(
            "SELECT total,favorites,videos,live,raw FROM photo_stat WHERE gated=?",
            [!self.criteria.apple_ok && (!self.scanning || project)],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]),
        )?;
        if project {
            let mut stmt=self.tx.db.prepare_cached("SELECT id,ungated_members,ungated_flags FROM photo WHERE EXISTS(SELECT 1 FROM asset a JOIN scan_seen x ON x.asset_pk=a.pk AND x.scope_id=a.scope_id JOIN scope s ON s.id=a.scope_id WHERE a.photo_id=photo.id AND s.provider=0)")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let Some(p) = self.projected(r.get(0)?)? else {
                    continue;
                };
                counts[0] += u32::from(r.get::<_, u32>(1)? == 0);
                let old = r.get::<_, i64>(2)?;
                for (i, bit) in [1, 2, 4, 8].into_iter().enumerate() {
                    counts[i + 1] += u32::from(old & bit == 0 && p.flags & bit != 0);
                }
            }
        }
        Ok(counts)
    }
    fn projected(&self, id: i64) -> Result<Option<crate::materialize::Photo>> {
        let db = self.tx.db;
        let mut inv = crate::materialize::Inventory::default();
        let mut stmt=db.prepare_cached("SELECT a.pk FROM asset a JOIN scope s ON s.id=a.scope_id WHERE a.photo_id=? AND a.eligible AND (s.provider<>0 OR EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk)) ORDER BY a.pk")?;
        for pk in stmt.query_map([id], |r| r.get(0))? {
            inv.add(db, pk?)?;
        }
        let members = std::mem::take(&mut inv.snapshots)
            .into_values()
            .flat_map(|s| s.assets)
            .collect::<Vec<_>>();
        if members.is_empty() {
            return Ok(None);
        }
        Ok(Some(inv.photo(
            &members,
            false,
            crate::materialize::zone(db)?,
        )))
    }
    fn matches_scan(&self, id: i64, mask: i64, section: Option<i64>) -> Result<bool> {
        if !self.scanning || mask.cast_unsigned() & self.flags.providers[0] == 0 {
            return Ok(true);
        }
        let c = &self.criteria;
        // The scan predicate already requires a non-Apple member or an
        // eligible witnessed asset. Unfiltered seeks need no metadata.
        if c.unfiltered() {
            return Ok(true);
        }
        let Some(mut p) = self.projected(id)? else {
            return Ok(false);
        };
        p.day = section;
        if c.require != 0 && p.flags & i64::from(c.require) == 0
            || p.flags & i64::from(c.exclude) != 0
        {
            return Ok(false);
        }
        if let Some(provider) = c.provider
            && p.mask.cast_unsigned() & self.flags.providers[provider as usize] == 0
        {
            return Ok(false);
        }
        if let Some((provider, name)) = &c.destination
            && !self
                .tx
                .photo_members(id, false)?
                .iter()
                .any(|m| m.asset.key.provider == *provider && m.asset.key.scope == *name)
        {
            return Ok(false);
        }
        let columns = Columns {
            open: c.apple_ok,
            scopes: &self.flags,
        };
        Ok(self.tx.meets_choices(&p, &c.choices)?
            && self.tx.matches_terms(id, &p, &c.terms, &columns)?)
    }

    /// Skip directly inside the covering time index. Fall back to the
    /// general cursor when a page can cross into the undated tail.
    pub fn dated_page(&self, anchor: &Seek, skip: u32, limit: u32) -> Result<Option<Vec<Seek>>> {
        let Some(instant) = anchor.instant else {
            return Ok(None);
        };
        if !(self.criteria.apple_ok || self.tx.fresh_apple_scan)
            || !self.whole_timeline()
            || anchor.ordinal.is_some()
            || skip >= 4096
            || !(1..=512).contains(&limit)
        {
            return Ok(None);
        }
        let (op, dir) = if self.criteria.descending {
            ("<=", "DESC")
        } else {
            (">=", "ASC")
        };
        let sql = format!(
            "SELECT id,sort_instant FROM photo WHERE sort_instant IS NOT NULL
             AND (sort_instant,id) {op} (?1,?2)
             ORDER BY sort_instant {dir},id {dir} LIMIT ?3 OFFSET ?4"
        );
        let page = self
            .tx
            .db
            .prepare_cached(&sql)?
            .query_map(params![instant, anchor.id, limit, skip], |row| {
                Ok(Seek {
                    id: row.get(0)?,
                    instant: row.get(1)?,
                    ..Seek::default()
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((page.len() == limit as usize).then_some(page))
    }

    /// These photos without the ones that a walk through this window would not reach.
    pub fn matching(&self, ids: &[i64]) -> Result<Vec<i64>> {
        if self.criteria.album.is_some() {
            return Err(StoreError::Invalid);
        }
        let mut stmt = self.tx.db.prepare_cached(&format!(
            "SELECT scope_mask,presence_class,local_day FROM photo WHERE {} AND id=?",
            self.predicate
        ))?;
        let mut found = vec![];
        for &id in ids {
            let args = self.args.iter().cloned().chain([Value::Integer(id)]);
            let mut rows = stmt.query(params_from_iter(args))?;
            if let Some(row) = rows.next()?
                && self.shows(id, row.get(0)?, row.get(1)?, row.get(2)?)?
            {
                found.push(id);
            }
        }
        Ok(found)
    }

    /// What the predicate cannot decide about a row that it accepted.
    fn shows(&self, id: i64, mask: i64, class: u8, section: Option<i64>) -> Result<bool> {
        if !self.matches_scan(id, mask, section)? {
            return Ok(false);
        }
        self.criteria.allowed.as_ref().map_or(Ok(true), |allowed| {
            Ok(allowed.contains(&self.visible_presence(id, class, mask)?))
        })
    }

    pub fn visit(
        &self,
        from: Option<&Seek>,
        inclusive: bool,
        visit: impl FnMut(Option<i32>, Seek) -> bool,
    ) -> Result<()> {
        self.ordered(from, inclusive, false, visit)
    }
    pub fn ordered(
        &self,
        from: Option<&Seek>,
        inclusive: bool,
        reverse: bool,
        mut visit: impl FnMut(Option<i32>, Seek) -> bool,
    ) -> Result<()> {
        let c = &self.criteria;
        // On cold launch an Apple-only catalog has no authorized photos
        // until the token check completes. Do not scan its entire sort index.
        if !c.apple_ok && !self.scanning && self.counts()?[0] == 0 {
            return Ok(());
        }
        if let Some(AlbumWindow::Members(id)) = c.album {
            return self.album_visit(id, from, inclusive, reverse, visit);
        }
        if matches!(c.album, Some(AlbumWindow::Empty)) {
            return Ok(());
        }
        let desc = c.descending ^ reverse;
        let order = if desc { "DESC" } else { "ASC" };
        let op = match (desc, inclusive) {
            (true, true) => "<=",
            (true, false) => "<",
            (false, true) => ">=",
            (false, false) => ">",
        };
        let grouped = c.by_name() && c.divisor > 0;
        let bucket = format!("coalesce(local_day/{},-2147483648)", c.divisor);
        for dated in [!reverse, reverse] {
            if c.by_name() && !dated
                || !c.by_name()
                    && from.is_some_and(|s| dated != s.instant.is_some() && dated != reverse)
            {
                continue;
            }
            let mut args = self.args.clone();
            let mut filter = self.predicate.clone();
            let instant = c.instant();
            let (columns, sort) = if c.by_name() {
                (
                    "local_day,sort_instant,sort_name".to_owned(),
                    "sort_name,id".to_owned(),
                )
            } else if dated {
                let _ = write!(filter, " AND {instant} IS NOT NULL");
                (format!("local_day,{instant},NULL"), format!("{instant},id"))
            } else {
                let _ = write!(filter, " AND {instant} IS NULL");
                ("local_day,NULL,NULL".to_owned(), "id".to_owned())
            };
            if let Some(s) = from.filter(|s| c.by_name() || dated == s.instant.is_some()) {
                let op = if matches!(c.album, Some(AlbumWindow::Candidates { .. })) {
                    if desc { "<=" } else { ">=" }
                } else {
                    op
                };
                if grouped {
                    let _ = write!(
                        filter,
                        " AND (-{bucket},sort_name,id) {op} (SELECT -{bucket},sort_name,id FROM photo WHERE id=?)"
                    );
                    args.push(Value::Integer(s.id));
                } else if c.by_name() && !c.apple_ok {
                    let _ = write!(
                        filter,
                        " AND (sort_name,id) {op} (SELECT sort_name,id FROM photo WHERE id=?)"
                    );
                    args.push(Value::Integer(s.id));
                } else if c.by_name() || dated {
                    let _ = write!(filter, " AND ({sort}) {op} (?,?)");
                    args.push(if c.by_name() {
                        Value::Text(s.name.clone().ok_or(StoreError::Invalid)?)
                    } else {
                        Value::Real(s.instant.ok_or(StoreError::Invalid)?)
                    });
                    args.push(Value::Integer(s.id));
                } else if s.instant.is_none() {
                    let _ = write!(filter, " AND id {op} ?");
                    args.push(Value::Integer(s.id));
                }
            }
            let sort = if grouped {
                format!("{bucket} DESC,sort_name,id")
            } else {
                sort.replace(',', &format!(" {order},"))
            };
            let sql = if let Some(AlbumWindow::Candidates { album, scope }) = c.album {
                let member_order = if reverse { "DESC" } else { "ASC" };
                format!("SELECT {columns},id,scope_mask,presence_class,a.pk FROM photo CROSS JOIN asset a INDEXED BY asset_photo ON a.photo_id=photo.id
                    WHERE {filter} AND {}
                    ORDER BY {sort} {order},a.pk {member_order}", candidates(album, scope))
            } else {
                format!(
                    "SELECT {columns},id,scope_mask,presence_class,NULL FROM photo WHERE {filter} ORDER BY {sort} {order}"
                )
            };
            if !self.visit_rows(&sql, args, from, inclusive, reverse, &mut visit)? {
                break;
            }
        }
        Ok(())
    }
    fn visit_rows(
        &self,
        sql: &str,
        args: Vec<Value>,
        from: Option<&Seek>,
        inclusive: bool,
        reverse: bool,
        visit: &mut impl FnMut(Option<i32>, Seek) -> bool,
    ) -> Result<bool> {
        let added = (self.criteria.order == Order::Added)
            .then(|| zone(self.tx.db))
            .transpose()?;
        let mut stmt = self.tx.db.prepare_cached(sql)?;
        let mut rows = stmt.query(params_from_iter(args))?;
        while let Some(r) = rows.next()? {
            if !self.shows(r.get(3)?, r.get(4)?, r.get(5)?, r.get(0)?)? {
                continue;
            }
            let section = match added {
                Some(zone) => r
                    .get::<_, Option<f64>>(1)?
                    .and_then(|instant| day(instant, zone))
                    .map(i32::try_from)
                    .transpose()
                    .map_err(|_| StoreError::Storage)?,
                None => r.get(0)?,
            };
            let seek = Seek {
                ordinal: r.get(6)?,
                instant: r.get(1)?,
                name: if self.criteria.apple_ok {
                    r.get(2)?
                } else {
                    None
                },
                id: r.get(3)?,
            };
            if let Some(start) = from.filter(|v| v.id == seek.id && seek.ordinal.is_some()) {
                let n = start.ordinal.ok_or(StoreError::Invalid)?;
                let pk = seek.ordinal.ok_or(StoreError::Invalid)?;
                if (if reverse { pk > n } else { pk < n }) || (!inclusive && pk == n) {
                    continue;
                }
            }
            if !visit(section, seek) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    // Derived at read time so existing catalogs need neither a reset nor a
    // backfill. Only RAW tiles touch the indexed original resource names.
    fn jpeg_companion(&self, id: i64, visible: Option<&crate::materialize::Photo>) -> Result<bool> {
        let mut stmt = self.tx.db.prepare_cached(
            "SELECT a.pk FROM asset a JOIN asset_resource r ON r.asset_pk=a.pk
             WHERE a.photo_id=? AND a.eligible AND r.role=0
             AND (r.name LIKE '%.jpg' OR r.name LIKE '%.jpeg' OR r.name LIKE '%.jpe')",
        )?;
        let mut rows = stmt.query([id])?;
        while let Some(row) = rows.next()? {
            let pk = row.get(0)?;
            if visible.is_none_or(|photo| photo.members.binary_search(&pk).is_ok()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn tiles(&self, ids: &[i64]) -> Result<Vec<Tile>> {
        let mut stmt=self.tx.db.prepare_cached(&format!("SELECT p.{},p.sort_name,p.flags&255,p.ungated_flags&255,p.scope_mask,p.presence_class,p.member_count,p.ungated_members,p.playback,
            a.native_id,a.revision,s.provider,s.name,EXISTS(SELECT 1 FROM selection WHERE asset_pk=a.pk)
            FROM photo p JOIN asset a ON a.pk=coalesce(?2,p.preview_asset)
            JOIN scope s ON s.id=a.scope_id WHERE p.id=?1", self.criteria.instant()))?;
        // A one-member photo with its exact preview in this scan needs
        // no reconstruction. Mixed groups still project each visible member.
        let mut witnessed = self.tx.db.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM photo p JOIN asset a ON a.pk=p.preview_asset
             JOIN scan_seen x ON x.asset_pk=a.pk AND x.scope_id=a.scope_id
             JOIN scope s ON s.id=a.scope_id WHERE p.id=? AND p.member_count=1
             AND a.photo_id=p.id AND a.eligible AND s.provider=0)",
        )?;
        let open = self.criteria.apple_ok;
        let mut result = Vec::with_capacity(ids.len());
        for &id in ids {
            let projected =
                if open || (self.scanning && witnessed.query_row([id], |r| r.get::<_, bool>(0))?) {
                    None
                } else {
                    let Some(p) = self.projected(id)? else {
                        continue;
                    };
                    Some(p)
                };
            let mut rows =
                stmt.query(rusqlite::params![id, projected.as_ref().map(|p| p.preview)])?;
            if let Some(r) = rows.next()? {
                let (mut badges, members, playback, status) = if let Some(p) = &projected {
                    (
                        u8::try_from(p.flags & 255).map_err(|_| StoreError::Storage)?,
                        u32::try_from(p.members.len()).map_err(|_| StoreError::Storage)?,
                        u8::try_from(p.playback).map_err(|_| StoreError::Storage)?,
                        classify(
                            u8::try_from(p.class).map_err(|_| StoreError::Storage)?,
                            p.mask,
                            &self.flags,
                        )?,
                    )
                } else {
                    (
                        r.get(2)?,
                        r.get(6)?,
                        r.get(8)?,
                        classify(r.get(5)?, r.get(4)?, &self.flags)?,
                    )
                };
                if badges & 8 != 0 && self.jpeg_companion(id, projected.as_ref())? {
                    badges |= 32;
                }
                result.push(Tile {
                    candidate: None,
                    cursor: Seek {
                        ordinal: None,
                        id,
                        instant: r.get(0)?,
                        name: if open && self.criteria.by_name() {
                            Some(r.get(1)?)
                        } else {
                            None
                        },
                    },
                    key: AssetKey {
                        provider: assets::provider(r.get(11)?)?,
                        scope: r.get(12)?,
                        asset_id: r.get(9)?,
                    },
                    revision: r.get(10)?,
                    badges,
                    presence: status,
                    selected: r.get(13)?,
                    members,
                    playback,
                });
            }
        }
        Ok(result)
    }
}

use crate::model::StoredAsset;
use rusqlite::params;

fn candidates(album: i64, scope: i64) -> String {
    format!(
        "a.scope_id={scope} AND a.eligible AND NOT EXISTS(SELECT 1 FROM album_member m
         WHERE m.album_id={album} AND m.native_id=a.native_id)"
    )
}

#[derive(Debug, Clone, Copy)]
pub enum AlbumWindow {
    Empty,
    Members(i64),
    Candidates { album: i64, scope: i64 },
}

#[derive(Debug, Clone, Copy)]
pub struct AlbumAccess {
    pub readable: u64,
    pub editable: u64,
    pub full: u64,
}
impl AlbumAccess {
    pub const CANONICAL: Self = Self {
        readable: u64::MAX,
        editable: u64::MAX,
        full: u64::MAX,
    };
}

#[derive(Debug)]
pub struct AlbumRow {
    pub id: i64,
    pub scope: i64,
    pub ordinal: i64,
    pub title: String,
    pub native: String,
    pub provider: Provider,
    pub name: String,
    pub permissions: String,
    pub readable: bool,
    pub editable: bool,
    pub full: bool,
    /// The title in the form that orders albums by name.
    pub title_key: String,
    pub kind: Option<String>,
}

#[derive(Debug)]
pub struct Member {
    pub asset: StoredAsset,
    pub description: Option<String>,
    pub operable: bool,
}

impl ReadTx<'_> {
    pub fn photo_members(&self, id: i64, open: bool) -> Result<Vec<Member>> {
        let mut stmt=self.db.prepare_cached(concat!("SELECT a.pk,(SELECT body FROM app_description WHERE asset=a.analysis_id),", operable!("a"), " FROM asset a JOIN scope s ON s.id=a.scope_id WHERE photo_id=? AND eligible AND (? OR s.provider<>0 OR EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk)) ORDER BY a.pk"))?;
        let mut rows = stmt.query(params![id, open])?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            out.push(Member {
                asset: assets::load(self.db, r.get(0)?)?,
                description: r.get(1)?,
                operable: r.get(2)?,
            });
        }
        Ok(out)
    }
    pub fn visible_id(&self, key: &AssetKey, open: bool) -> Result<Option<i64>> {
        Ok(self.visible_identity(key, open)?.map(|(photo, _)| photo))
    }
    pub fn visible_identity(&self, key: &AssetKey, open: bool) -> Result<Option<(i64, i64)>> {
        Ok(self.db.prepare_cached("SELECT a.photo_id,a.pk FROM scope s JOIN asset a ON s.id=a.scope_id WHERE s.provider=? AND s.name=? AND a.native_id=? AND a.eligible AND a.photo_id IS NOT NULL AND (? OR s.provider<>0 OR EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk))")?.query_row(params![key.provider as u8,key.scope,key.asset_id,open],|r|Ok((r.get(0)?,r.get(1)?))).optional()?)
    }
    pub fn scope_rows(&self, open: bool) -> Result<Vec<ScopeRow>> {
        // A refresh and its final publication can request the same cold
        // aggregate concurrently. Serialize only this snapshot's open
        // summaries; the catalog, the publication and gated reads stay free.
        let cache = self
            .open_scopes
            .as_ref()
            .filter(|_| open)
            .map(|cache| cache.lock().map_err(|_| StoreError::Storage))
            .transpose()?;
        if let Some(rows) = cache.as_deref().and_then(Option::as_ref) {
            return Ok(rows.clone());
        }
        // Before the Apple grant, start at the (usually empty) witnessed
        // set. Looking up scan_seen for every saved asset stalls cold starts.
        let mut stmt = self.db.prepare_cached(
            "SELECT s.provider,s.name,s.bit,s.scanned_at,
                    count(a.pk),coalesce(sum(NOT a.fingerprints_complete),0)
               FROM scope s LEFT JOIN asset a ON a.scope_id=s.id AND a.eligible
              WHERE ?1 OR s.provider<>0
              GROUP BY s.id
              UNION ALL
             SELECT s.provider,s.name,s.bit,s.scanned_at,
                    count(a.pk),coalesce(sum(NOT a.fingerprints_complete),0)
               FROM scope s LEFT JOIN scan_seen x ON x.scope_id=s.id
               LEFT JOIN asset a ON a.pk=x.asset_pk AND a.scope_id=s.id AND a.eligible
              WHERE NOT ?1 AND s.provider=0
              GROUP BY s.id ORDER BY 1,2",
        )?;
        let mut rows = stmt.query([open])?;
        let mut result = vec![];
        while let Some(r) = rows.next()? {
            result.push(ScopeRow {
                provider: assets::provider(r.get(0)?)?,
                name: r.get(1)?,
                bit: r.get(2)?,
                date: r.get(3)?,
                count: r.get(4)?,
                pending: r.get(5)?,
            });
        }
        if let Some(mut cache) = cache {
            *cache = Some(result.clone());
        }
        Ok(result)
    }
    pub fn albums_page(
        &self,
        open: bool,
        access: AlbumAccess,
        after: (i64, i64),
        limit: u32,
        key: Option<(Provider, &str, &str)>,
        photo: Option<i64>,
    ) -> Result<Vec<AlbumRow>> {
        let mut stmt=self.db.prepare_cached("SELECT b.id,b.scope_id,b.ordinal,b.title,b.native_id,s.provider,s.name,coalesce(json_extract(b.body,'$.permissions'),b.body),s.bit,t.access,
 (t.access IN (0,1) AND (?9 & (1 << s.bit))<>0) AS readable,b.title_key,b.kind
 FROM album b JOIN scope s ON b.scope_id=s.id JOIN album_scope t ON t.scope_id=s.id
 WHERE (?1 OR s.provider<>0) AND (b.scope_id,b.ordinal)>(?2,?3) AND (?4 IS NULL OR (s.provider,s.name,b.native_id)=(?4,?5,?6))
 AND (?7 IS NULL OR (readable AND EXISTS(SELECT 1 FROM asset a INDEXED BY asset_photo CROSS JOIN album_member m INDEXED BY album_member_asset ON m.native_id=a.native_id AND m.album_id=b.id WHERE a.scope_id=b.scope_id AND a.photo_id=?7)))
 ORDER BY b.scope_id,b.ordinal LIMIT ?8")?;
        let rows = stmt.query(params![
            open,
            after.0,
            after.1,
            key.map(|v| v.0 as u8),
            key.map(|v| v.1),
            key.map(|v| v.2),
            photo,
            limit,
            access.readable.cast_signed()
        ])?;
        names::album_rows(rows, access)
    }
    pub fn album_stats(&self, id: i64) -> Result<(u32, Option<i64>)> {
        Ok(self.db.prepare_cached("SELECT count(DISTINCT a.photo_id),a.photo_id,min(m.ordinal) FROM album_member m JOIN album b ON b.id=m.album_id JOIN asset a ON a.scope_id=b.scope_id AND a.native_id=m.native_id WHERE m.album_id=? AND a.photo_id IS NOT NULL")?.query_row([id],|r|Ok((r.get(0)?,r.get(1)?)))?)
    }
}
#[derive(Debug, Clone)]
pub struct ScopeRow {
    pub provider: Provider,
    pub name: String,
    pub bit: u32,
    pub date: Option<f64>,
    pub count: u32,
    pub pending: u32,
}
impl Browse<'_> {
    fn album_visit(
        &self,
        id: i64,
        from: Option<&Seek>,
        inclusive: bool,
        reverse: bool,
        mut visit: impl FnMut(Option<i32>, Seek) -> bool,
    ) -> Result<()> {
        if let Some(newest) = self.criteria.album_newest_first {
            return self.dated_album(id, newest ^ reverse, reverse, from, inclusive, visit);
        }
        let mut args = self.args.clone();
        let mut predicate = self.predicate.clone();
        let _ = write!(predicate, " AND m.album_id={id}");
        if let Some(s) = from {
            let op = match (reverse, inclusive) {
                (false, true) => ">=",
                (false, false) => ">",
                (true, true) => "<=",
                (true, false) => "<",
            };
            let _ = write!(predicate, " AND m.ordinal {op} ?");
            args.push(Value::Integer(s.ordinal.ok_or(StoreError::Invalid)?));
        }
        let order = if reverse { "DESC" } else { "ASC" };
        let sql = format!(
            "SELECT photo.id,m.ordinal,scope_mask,presence_class,local_day FROM album_member m JOIN asset a ON a.native_id=m.native_id AND a.scope_id=(SELECT scope_id FROM album WHERE id={id}) JOIN photo ON photo.id=a.photo_id WHERE {predicate} AND NOT EXISTS(SELECT 1 FROM asset other JOIN album_member prior ON prior.native_id=other.native_id AND prior.album_id=m.album_id WHERE other.photo_id=a.photo_id AND other.scope_id=a.scope_id AND prior.ordinal<m.ordinal) ORDER BY m.ordinal {order}"
        );
        let mut stmt = self.tx.db.prepare_cached(&sql)?;
        let mut rows = stmt.query(params_from_iter(args))?;
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            if !self.shows(id, r.get(2)?, r.get(3)?, r.get(4)?)? {
                continue;
            }
            if !visit(
                None,
                Seek {
                    id,
                    ordinal: Some(r.get(1)?),
                    ..Seek::default()
                },
            ) {
                break;
            }
        }
        Ok(())
    }
    fn visible_presence(&self, id: i64, code: u8, mask: i64) -> Result<Presence> {
        let apple = self.flags.providers[0];
        if self.criteria.apple_ok || mask.cast_unsigned() & apple == 0 {
            return classify(code, mask, &self.flags);
        }
        let p = self.projected(id)?.ok_or(StoreError::Stale)?;
        classify(
            u8::try_from(p.class).map_err(|_| StoreError::Storage)?,
            p.mask,
            &self.flags,
        )
    }
    pub fn window_tiles(&self, seeks: &[Seek]) -> Result<Vec<Tile>> {
        let mut tiles = self.tiles(&seeks.iter().map(|s| s.id).collect::<Vec<_>>())?;
        if tiles.len() != seeks.len() {
            return Err(StoreError::Stale);
        }
        for (tile, seek) in tiles.iter_mut().zip(seeks) {
            tile.cursor = seek.clone();
            if let Some(AlbumWindow::Members(album)) = self.criteria.album {
                let asset = self
                    .tx
                    .db
                    .prepare_cached(
                        "SELECT a.pk FROM album_member m JOIN album b ON b.id=m.album_id
                     JOIN asset a ON a.scope_id=b.scope_id AND a.native_id=m.native_id
                     WHERE m.album_id=? AND m.ordinal=? AND a.photo_id=?",
                    )?
                    .query_row(rusqlite::params![album, seek.ordinal, seek.id], |row| {
                        row.get(0)
                    })?;
                tile.candidate = Some(assets::load(self.tx.db, asset)?.key);
            }
            if matches!(self.criteria.album, Some(AlbumWindow::Candidates { .. })) {
                tile.candidate =
                    Some(assets::load(self.tx.db, seek.ordinal.ok_or(StoreError::Invalid)?)?.key);
            }
        }
        Ok(tiles)
    }
}
impl ReadTx<'_> {
    pub fn scope_headers(&self) -> Result<Vec<ScopeRow>> {
        let mut stmt = self.db.prepare_cached(
            "SELECT provider,name,bit,scanned_at FROM scope ORDER BY provider,name",
        )?;
        let mut rows = stmt.query([])?;
        let mut result = vec![];
        while let Some(r) = rows.next()? {
            result.push(ScopeRow {
                provider: assets::provider(r.get(0)?)?,
                name: r.get(1)?,
                bit: r.get(2)?,
                date: r.get(3)?,
                count: 0,
                pending: 0,
            });
        }
        Ok(result)
    }
}
impl ReadTx<'_> {
    /// Keep the immutable attempts for recovery and audit. The history page
    /// omits an interrupted attempt only after a later, verified transfer of
    /// the exact same source snapshot, intent, destination and originals.
    pub fn transfer_history(
        &self,
        after: Option<(f64, &str)>,
        limit: u32,
    ) -> Result<Vec<crate::model::TransferReceipt>> {
        use crate::model::TransferPhase;
        let (date, id) = after.unwrap_or((f64::INFINITY, ""));
        self.db
            .prepare_cached(
                "SELECT r.body FROM receipt r
             WHERE (r.created_at,r.id)<(?,?) AND (r.phase<>? OR NOT EXISTS (
                SELECT 1 FROM receipt_member m
                JOIN receipt_member n ON n.provider=m.provider AND n.scope=m.scope
                    AND n.native_id=m.native_id AND n.side=0
                JOIN receipt v ON v.id=n.receipt_id
                WHERE m.receipt_id=r.id AND m.side=0 AND v.created_at>r.created_at
                  AND v.phase<>? AND v.intent=r.intent
                  AND v.destination_provider=r.destination_provider
                  AND v.destination_scope=r.destination_scope
                  AND json_extract(v.body,'$.source')=json_extract(r.body,'$.source')
                  AND json_extract(v.body,'$.signatures')=json_extract(r.body,'$.signatures')
             ))
             ORDER BY r.created_at DESC,r.id DESC LIMIT ?",
            )?
            .query_map(
                params![
                    date,
                    id,
                    TransferPhase::Copying as i64,
                    TransferPhase::Copying as i64,
                    limit
                ],
                |r| r.get::<_, String>(0),
            )?
            .map(|r| Ok(serde_json::from_str(&r?)?))
            .collect()
    }

    pub fn recent_receipts(
        &self,
        after: Option<(f64, &str)>,
        limit: u32,
    ) -> Result<Vec<crate::model::TransferReceipt>> {
        let (date, id) = after.unwrap_or((f64::INFINITY, ""));
        self.db.prepare_cached("SELECT body FROM receipt WHERE (created_at,id)<(?,?) ORDER BY created_at DESC,id DESC LIMIT ?")?.query_map(params![date,id,limit],|r|r.get::<_,String>(0))?.map(|r|Ok(serde_json::from_str(&r?)?)).collect()
    }
    pub fn history<R: crate::journal::JournalRecord>(
        &self,
        after: Option<i64>,
        limit: u32,
    ) -> Result<Vec<(i64, R)>> {
        self.db.prepare_cached("SELECT ordinal,body FROM journal WHERE family=? AND ordinal<? AND phase>=0 ORDER BY ordinal DESC LIMIT ?")?.query_map(params![R::FAMILY as i64,after.unwrap_or(i64::MAX),limit],|r|Ok((r.get(0)?,r.get::<_,String>(1)?)))?.map(|r|{let (n,body)=r?;Ok((n,serde_json::from_str(&body)?))}).collect()
    }
    pub fn history_count(&self, family: crate::journal::JournalFamily) -> Result<u32> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM journal WHERE family=? AND phase>=0",
            [family as i64],
            |r| r.get(0),
        )?)
    }
    pub fn trash_counts(&self, open: bool) -> Result<Vec<(Provider, String, u32)>> {
        let mut stmt=self.db.prepare_cached("SELECT provider,name,count(*) FROM trash_item t JOIN scope s ON t.scope_id=s.id WHERE (? OR provider<>0) GROUP BY s.id")?;
        let mut rows = stmt.query([open])?;
        let mut result = vec![];
        while let Some(r) = rows.next()? {
            result.push((assets::provider(r.get(0)?)?, r.get(1)?, r.get(2)?));
        }
        Ok(result)
    }
    pub fn trash_rows<T: serde::de::DeserializeOwned>(
        &self,
        provider: Provider,
        name: &str,
        after: Option<i64>,
        limit: u32,
    ) -> Result<Vec<(i64, T)>> {
        self.db.prepare_cached("SELECT ordinal,body FROM trash_item WHERE scope_id=(SELECT id FROM scope WHERE provider=? AND name=?) AND ordinal>? ORDER BY ordinal LIMIT ?")?.query_map(params![provider as u8,name,after.unwrap_or(i64::MIN),limit],|r|Ok((r.get(0)?,r.get::<_,String>(1)?)))?.map(|r|{let (n,body)=r?;Ok((n,serde_json::from_str(&body)?))}).collect()
    }
}
#[cfg(feature = "test-support")]
impl WriteTx<'_> {
    pub fn seed_hits(&self, limit: u32) -> Result<()> {
        self.db.execute_batch(
            "INSERT INTO models VALUES('fixture','{\"dimensions\":2}',1,1);
 INSERT INTO generations VALUES(1,'fixture','{}',100,'ready',NULL);
 INSERT INTO shards VALUES(1,1,'ready');",
        )?;
        self.db.execute(
            "INSERT INTO jobs SELECT pk,1,scope_id,analysis_id,analysis_revision,'done',1,NULL FROM asset
             WHERE analysis_ready ORDER BY pk LIMIT ?",
            [limit],
        )?;
        self.db.execute(
            "INSERT INTO index_vectors SELECT id,1,1.0,X'0100' FROM jobs WHERE generation=1",
            [],
        )?;
        Ok(())
    }
}
