//! Keywords, people, places and labels that many photos can share.
use crate::{Result, folding::same_kana, insight::SceneLabel, metadata::AssetPerson};
use rusqlite::{Connection, params};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FacetKind {
    Keyword,
    Person,
    Place,
    Label,
}

/// People belong to one library, everything else to all of them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Facet {
    kind: i64,
    scope: i64,
    native: String,
    name: String,
}

impl Facet {
    pub(crate) fn shared(kind: FacetKind, name: &str) -> Self {
        Self {
            kind: kind as i64,
            scope: 0,
            native: same_kana(name),
            name: name.into(),
        }
    }

    pub(crate) fn person(scope: i64, person: &AssetPerson) -> Self {
        Self {
            kind: FacetKind::Person as i64,
            scope,
            native: person.id.clone(),
            name: person.name.clone(),
        }
    }

    pub(crate) fn label(label: SceneLabel) -> Self {
        Self {
            kind: FacetKind::Label as i64,
            scope: 0,
            native: (label as u8).to_string(),
            name: String::new(),
        }
    }

    pub(crate) fn identity(&self) -> (i64, i64, &str) {
        (self.kind, self.scope, &self.native)
    }

    /// Spellings of one keyword share a name, but the name of a person can be corrected.
    fn renames(&self, stored: &Self) -> bool {
        self.kind == FacetKind::Person as i64 && self.name != stored.name
    }
}

fn stored(db: &Connection, pk: i64) -> Result<Vec<(i64, Facet)>> {
    Ok(db
        .prepare_cached(
            "SELECT f.id,f.kind,f.scope_id,f.native_id,f.name
             FROM asset_facet x JOIN facet f ON f.id=x.facet_id WHERE x.asset_pk=?
             ORDER BY f.kind,f.scope_id,f.native_id",
        )?
        .query_map([pk], |row| {
            Ok((
                row.get(0)?,
                Facet {
                    kind: row.get(1)?,
                    scope: row.get(2)?,
                    native: row.get(3)?,
                    name: row.get(4)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

fn same(stored: &[(i64, Facet)], wanted: &[Facet]) -> bool {
    let mut pairs = stored.iter().zip(wanted);
    stored.len() == wanted.len() && pairs.all(|(s, w)| s.1.identity() == w.identity())
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn matches(db: &Connection, pk: i64, wanted: &[Facet]) -> Result<bool> {
    Ok(same(&stored(db, pk)?, wanted))
}

/// `wanted` is ordered by identity, like the stored rows. Only a photo whose facts were just
/// read may rename a person: another one can still carry the name from before a correction.
pub(crate) fn put(db: &Connection, pk: i64, wanted: &[Facet], just_read: bool) -> Result<()> {
    let stored = stored(db, pk)?;
    let mut pairs = wanted.iter().zip(&stored);
    if same(&stored, wanted) && !(just_read && pairs.any(|(w, s)| w.renames(&s.1))) {
        return Ok(());
    }
    db.prepare_cached("DELETE FROM asset_facet WHERE asset_pk=?")?
        .execute([pk])?;
    let mut insert = db.prepare_cached(
        "INSERT INTO facet(kind,scope_id,native_id,name,folded) VALUES(?,?,?,?,?)
         ON CONFLICT(kind,scope_id,native_id) DO UPDATE SET
             name=CASE WHEN ?7 AND kind=?6 THEN excluded.name ELSE name END,
             folded=CASE WHEN ?7 AND kind=?6 THEN excluded.folded ELSE folded END
         RETURNING id",
    )?;
    let mut link = db.prepare_cached("INSERT INTO asset_facet VALUES(?,?)")?;
    for facet in wanted {
        let id: i64 = insert.query_row(
            params![
                facet.kind,
                facet.scope,
                facet.native,
                facet.name,
                same_kana(&facet.name),
                FacetKind::Person as i64,
                just_read
            ],
            |row| row.get(0),
        )?;
        link.execute([id, pk])?;
    }
    let mut prune = db.prepare_cached(
        "DELETE FROM facet WHERE id=?1
         AND NOT EXISTS(SELECT 1 FROM asset_facet WHERE facet_id=?1)",
    )?;
    for (id, _) in stored {
        prune.execute([id])?;
    }
    Ok(())
}
