//! Conditions on what is known about a photo. A photo meets them with its visible copies together.
use crate::{ReadTx, Result, facets::FacetKind, materialize::Photo};
use rusqlite::{OptionalExtension, params};

/// The alternatives inside one choice are joined by OR. All choices have to apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// Any bit of `any`, or not a single bit of one of `lacking`.
    Flags {
        any: i64,
        lacking: Vec<i64>,
    },
    /// A copy with one of these keywords, people or labels.
    Facet(Vec<i64>),
    WithoutAlbum,
}

fn list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

impl Choice {
    /// `open` is the Apple grant. Without it only the copies of other libraries count.
    pub(crate) fn predicate(&self, open: bool) -> String {
        let shown = if open {
            ""
        } else {
            " AND a.scope_id IN (SELECT id FROM scope WHERE provider<>0)"
        };
        match self {
            Self::Flags { any, lacking } => {
                let field = if open { "flags" } else { "ungated_flags" };
                let mut clauses = vec![];
                if *any != 0 {
                    clauses.push(format!("({field}&{any})<>0"));
                }
                clauses.extend(lacking.iter().map(|bits| format!("({field}&{bits})=0")));
                if clauses.is_empty() {
                    "0".into()
                } else {
                    format!("({})", clauses.join(" OR "))
                }
            }
            Self::Facet(ids) => format!(
                "photo.id IN (SELECT a.photo_id FROM asset_facet x JOIN asset a ON a.pk=x.asset_pk
                 WHERE x.facet_id IN ({}) AND a.photo_id IS NOT NULL{shown})",
                list(ids)
            ),
            Self::WithoutAlbum => format!(
                "photo.id NOT IN (SELECT a.photo_id FROM album b
                 JOIN album_member m ON m.album_id=b.id
                 JOIN asset a ON a.scope_id=b.scope_id AND a.native_id=m.native_id
                 WHERE b.kind IS NOT 'smart' AND a.photo_id IS NOT NULL{shown})"
            ),
        }
    }
}

impl ReadTx<'_> {
    /// `photo` only holds the copies that a running scan may already show.
    pub(crate) fn meets_choices(&self, photo: &Photo, choices: &[Choice]) -> Result<bool> {
        for choice in choices {
            let met = match choice {
                Choice::Flags { any, lacking } => {
                    photo.flags & any != 0 || lacking.iter().any(|bits| photo.flags & bits == 0)
                }
                Choice::Facet(ids) => self.any_member(
                    photo,
                    &format!(
                        "SELECT EXISTS(SELECT 1 FROM asset_facet
                         WHERE asset_pk=?1 AND facet_id IN ({}))",
                        list(ids)
                    ),
                )?,
                Choice::WithoutAlbum => !self.any_member(
                    photo,
                    "SELECT EXISTS(SELECT 1 FROM asset a
                     JOIN album_member m ON m.native_id=a.native_id
                     JOIN album b ON b.id=m.album_id AND b.scope_id=a.scope_id
                     WHERE a.pk=?1 AND b.kind IS NOT 'smart')",
                )?,
            };
            if !met {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn any_member(&self, photo: &Photo, sql: &str) -> Result<bool> {
        let mut stmt = self.db.prepare_cached(sql)?;
        for pk in &photo.members {
            if stmt.query_row([pk], |row| row.get(0))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `scope` names the library of a person. `native` is folded for everything else.
    pub fn facet(&self, kind: FacetKind, scope: Option<&str>, native: &str) -> Result<Option<i64>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT id FROM facet WHERE kind=?1 AND native_id=?3
                 AND scope_id IN (SELECT id FROM scope WHERE name=?2 UNION ALL
                     SELECT 0 WHERE ?2 IS NULL)",
            )?
            .query_row(params![kind as i64, scope, native], |row| row.get(0))
            .optional()?)
    }
}
