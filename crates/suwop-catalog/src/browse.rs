use crate::{
    PresenceClass, ReadTx, Result, ScopeFlags, StoreError, WriteTx, assets,
    model::{AssetKey, Presence, Provider},
    presence,
};
use rusqlite::{OptionalExtension, params_from_iter, types::Value};
use std::fmt::Write;

#[derive(Debug, Default)]
pub struct Criteria {
    pub apple_ok: bool,
    pub current: u64,
    pub full: u64,
    pub descending: bool,
    pub by_name: bool,
    pub divisor: i32,
    pub require: u8,
    pub exclude: u8,
    pub provider: Option<Provider>,
    pub destination: Option<(Provider, String)>,
    pub tokens: Vec<String>,
    pub allowed: Option<Vec<Presence>>,
}

#[derive(Debug, Default, Clone)]
pub struct Seek {
    pub instant: Option<f64>,
    pub name: Option<String>,
    pub id: i64,
}

#[derive(Debug)]
pub struct Tile {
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
    pub fn set_timeline_zone(&self, zone: &str) -> std::result::Result<(), crate::CommitError> {
        let mut after = 0;
        if self.write(|tx| tx.timeline_zone(zone))?.value {
            while let Some(pk) = self.write(|tx| tx.refresh_dates(after))?.value {
                after = pk;
            }
        }
        Ok(())
    }
}
impl WriteTx<'_> {
    fn timeline_zone(&mut self, zone: &str) -> Result<bool> {
        let tz: chrono_tz::Tz = zone.parse().map_err(|_| StoreError::Invalid)?;
        if crate::materialize::zone(self.db)? != tz {
            self.db.execute(
                "INSERT OR REPLACE INTO kv(key,body) VALUES('timeline.zone',?)",
                [serde_json::to_string(zone)?],
            )?;
            self.changes.layout = true;
            return Ok(true);
        }
        Ok(false)
    }
    fn refresh_dates(&mut self, after: i64) -> Result<Option<i64>> {
        let ids = self
            .db
            .prepare_cached("SELECT pk FROM asset WHERE pk>? ORDER BY pk LIMIT 256")?
            .query_map([after], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for &pk in &ids {
            self.touch_old(pk)?;
        }
        Ok(ids.last().copied())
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
    args: Vec<Value>,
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
        if !criteria.tokens.is_empty() {
            predicate.push_str(" AND EXISTS(SELECT 1 FROM photo_text WHERE photo_id=photo.id");
            let text = if criteria.apple_ok {
                "text"
            } else {
                "coalesce(ungated_text,text)"
            };
            for token in &criteria.tokens {
                let _ = write!(predicate, " AND instr({text},?)>0");
                args.push(Value::Text(token.clone()));
            }
            predicate.push(')');
        }
        Ok(Browse {
            tx: self,
            criteria,
            flags,
            predicate,
            args,
        })
    }
}
impl Browse<'_> {
    pub fn counts(&self) -> Result<[u32; 5]> {
        Ok(self.tx.db.query_row(
            "SELECT total,favorites,videos,live,raw FROM photo_stat WHERE gated=?",
            [!self.criteria.apple_ok],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]),
        )?)
    }

    pub fn visit(
        &self,
        from: Option<&Seek>,
        inclusive: bool,
        mut visit: impl FnMut(Option<i32>, Seek) -> bool,
    ) -> Result<()> {
        let c = &self.criteria;
        let order = if c.descending { "DESC" } else { "ASC" };
        let op = match (c.descending, inclusive) {
            (true, true) => "<=",
            (true, false) => "<",
            (false, true) => ">=",
            (false, false) => ">",
        };
        let grouped = c.by_name && c.divisor > 0;
        let bucket = format!("coalesce(local_day/{},-2147483648)", c.divisor);
        for dated in [true, false] {
            if c.by_name && !dated
                || !c.by_name && dated && from.is_some_and(|s| s.instant.is_none())
            {
                continue;
            }
            let mut args = self.args.clone();
            let mut filter = self.predicate.clone();
            let (columns, sort) = if c.by_name {
                ("local_day,sort_instant,sort_name", "sort_name,id")
            } else if dated {
                filter.push_str(" AND sort_instant IS NOT NULL");
                ("local_day,sort_instant,NULL", "sort_instant,id")
            } else {
                filter.push_str(" AND sort_instant IS NULL");
                ("NULL,NULL,NULL", "id")
            };
            if let Some(s) = from {
                if grouped {
                    let _ = write!(
                        filter,
                        " AND (-{bucket},sort_name,id) {op} (SELECT -{bucket},sort_name,id FROM photo WHERE id=?)"
                    );
                    args.push(Value::Integer(s.id));
                } else if c.by_name && !c.apple_ok {
                    let _ = write!(
                        filter,
                        " AND (sort_name,id) {op} (SELECT sort_name,id FROM photo WHERE id=?)"
                    );
                    args.push(Value::Integer(s.id));
                } else if c.by_name || dated {
                    let _ = write!(filter, " AND ({sort}) {op} (?,?)");
                    args.push(if c.by_name {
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
            let sql = format!(
                "SELECT {columns},id,scope_mask,presence_class FROM photo WHERE {filter} ORDER BY {sort} {order}"
            );
            let mut stmt = self.tx.db.prepare_cached(&sql)?;
            let mut rows = stmt.query(params_from_iter(args))?;
            while let Some(r) = rows.next()? {
                if let Some(allowed) = &c.allowed {
                    let p = classify(r.get(5)?, r.get(4)?, &self.flags)?;
                    if !allowed.contains(&p) {
                        continue;
                    }
                }
                if !visit(
                    r.get(0)?,
                    Seek {
                        instant: r.get(1)?,
                        name: if c.apple_ok { r.get(2)? } else { None },
                        id: r.get(3)?,
                    },
                ) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    pub fn tiles(&self, ids: &[i64]) -> Result<Vec<Tile>> {
        let mut stmt=self.tx.db.prepare_cached("SELECT p.sort_instant,p.sort_name,p.flags,p.ungated_flags,p.scope_mask,p.presence_class,p.member_count,p.ungated_members,p.playback,
            a.native_id,a.revision,s.provider,s.name,EXISTS(SELECT 1 FROM selection WHERE asset_pk=a.pk)
            FROM photo p JOIN asset a ON a.pk=CASE WHEN ?2 THEN p.preview_asset ELSE
            (SELECT b.pk FROM asset b JOIN scope t ON t.id=b.scope_id WHERE b.photo_id=p.id AND t.provider<>0 ORDER BY b.pk LIMIT 1) END
            JOIN scope s ON s.id=a.scope_id WHERE p.id=?1")?;
        let open = self.criteria.apple_ok;
        let mut result = Vec::with_capacity(ids.len());
        for &id in ids {
            let mut rows = stmt.query(rusqlite::params![id, open])?;
            if let Some(r) = rows.next()? {
                let badges: u8 = r.get(if open { 2 } else { 3 })?;
                result.push(Tile {
                    cursor: Seek {
                        id,
                        instant: r.get(0)?,
                        name: if open && self.criteria.by_name {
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
                    presence: classify(r.get(5)?, r.get(4)?, &self.flags)?,
                    selected: r.get(13)?,
                    members: r.get(if open { 6 } else { 7 })?,
                    playback: if open {
                        r.get(8)?
                    } else if badges & 4 != 0 {
                        2
                    } else {
                        (badges & 2) >> 1
                    },
                });
            }
        }
        Ok(result)
    }
}
