//! The values that would narrow a window further, each with the photos that would be left.
use super::{Browse, totals::TEXTS};
use crate::{
    Result, assets,
    facets::FacetKind,
    folding::same_kana,
    model::Provider,
    search::{Columns, Term, alternatives},
};
use rusqlite::{params_from_iter, types::Value};

#[derive(Debug)]
pub struct CommonFacet {
    /// The library of a person.
    pub scope: Option<String>,
    pub native: String,
    pub name: String,
    pub photos: u32,
}

#[derive(Debug)]
pub struct CommonAlbum {
    pub provider: Provider,
    pub scope: String,
    pub native: String,
    pub title: String,
    pub photos: u32,
}

fn list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

impl Browse<'_> {
    pub fn photos(&self) -> Result<u32> {
        let (population, args) = self.population()?;
        let sql = format!("SELECT count(*) FROM photo WHERE {population}");
        let mut stmt = self.tx.db.prepare_cached(&sql)?;
        Ok(stmt.query_row(params_from_iter(args), |row| row.get(0))?)
    }

    /// How many photos also meet each of these lists of terms. Nothing during a scan, which has
    /// to look at every photo by itself.
    /// AND and OR would compute both of their sides outside of a filter, so `iif` and CASE keep
    /// the costly ones from running.
    pub fn photos_with(&self, added: &[Vec<Term>]) -> Result<Option<Vec<u32>>> {
        if self.scanning {
            return Ok(None);
        }
        if added.is_empty() {
            return Ok(Some(vec![]));
        }
        let columns = Columns {
            open: self.criteria.apple_ok,
            scopes: &self.flags,
        };
        let mut args = vec![];
        let sums = added.iter().map(|terms| {
            let met = terms.iter().map(|term| {
                let any = alternatives(term, &columns, "words.", &mut args);
                format!("iif(CASE WHEN {} THEN 1 END,", any.join(" THEN 1 WHEN "))
            });
            let met = met.collect::<String>();
            format!("coalesce(sum({met}1{}),0)", ",0)".repeat(terms.len()))
        });
        let sums = sums.collect::<Vec<_>>().join(",");
        let (population, window) = self.population()?;
        args.extend(window);
        let mut stmt = self.tx.db.prepare_cached(&format!(
            "SELECT {sums} FROM photo{TEXTS} WHERE {population}"
        ))?;
        let counts = stmt.query_row(params_from_iter(args), |row| {
            (0..added.len()).map(|column| row.get(column)).collect()
        })?;
        Ok(Some(counts))
    }

    pub fn years(&self) -> Result<Vec<(i32, u32)>> {
        let (population, args) = self.population()?;
        let mut stmt = self.tx.db.prepare_cached(&format!(
            "SELECT local_day/10000 AS year,count(*) FROM photo
             WHERE {population} AND local_day IS NOT NULL GROUP BY year"
        ))?;
        let rows = stmt.query_map(params_from_iter(args), |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Copies `a` that may be shown and belong to a photo of this window.
    fn copies(&self) -> Result<(String, Vec<Value>)> {
        if self.criteria.apple_ok && self.criteria.unfiltered() {
            return Ok(("a.photo_id IS NOT NULL".into(), vec![]));
        }
        let (population, args) = self.population()?;
        let shown = if self.criteria.apple_ok {
            ""
        } else {
            "(a.scope_id IN (SELECT id FROM scope WHERE provider<>0) OR EXISTS(
                 SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk)) AND "
        };
        let window = format!("{shown}a.photo_id IN (SELECT id FROM photo WHERE {population})");
        Ok((window, args))
    }

    /// The facets that most copies carry. Names that start with `word` come before those that
    /// only contain it. Both are folded. An index on `x.asset_pk` would make SQLite probe the
    /// whole window for every facet, which the plus prevents.
    fn shortlist(
        &self,
        kind: FacetKind,
        word: &str,
        except: &[i64],
        limit: u32,
    ) -> Result<(String, Vec<Value>)> {
        let mut args = vec![Value::Text(word.into()), Value::Integer(kind as i64)];
        let copies = if self.criteria.apple_ok && self.criteria.unfiltered() {
            String::new()
        } else {
            let (copies, window) = self.copies()?;
            args.extend(window);
            format!("AND +x.asset_pk IN (SELECT a.pk FROM asset a WHERE {copies})")
        };
        args.push(Value::Integer(i64::from(limit)));
        let sql = format!(
            "SELECT f.id,f.scope_id,f.native_id,f.name,f.folded,instr(f.folded,?) AS at
             FROM facet f CROSS JOIN asset_facet x ON x.facet_id=f.id
             WHERE f.kind=? AND at>0 AND (f.name<>'' OR f.kind={}) AND f.id NOT IN ({}) {copies}
             GROUP BY f.id ORDER BY at<>1,count(*) DESC,f.folded,f.id LIMIT ?",
            FacetKind::Label as i64,
            list(except)
        );
        Ok((sql, args))
    }

    pub fn common_names(&self, kind: FacetKind, word: &str, limit: u32) -> Result<Vec<String>> {
        let (shortlist, args) = self.shortlist(kind, word, &[], limit)?;
        let mut stmt = self
            .tx
            .db
            .prepare_cached(&format!("SELECT name FROM ({shortlist})"))?;
        let names = stmt.query_map(params_from_iter(args), |row| row.get(0))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }

    /// Counting photos instead of their copies is slow, so only a few facets get that far.
    pub fn common_facets(
        &self,
        kind: FacetKind,
        word: &str,
        except: &[i64],
        limit: u32,
    ) -> Result<Vec<CommonFacet>> {
        let (shortlist, mut args) = self.shortlist(kind, word, except, limit.saturating_mul(4))?;
        let (copies, window) = self.copies()?;
        args.extend(window);
        args.push(Value::Integer(i64::from(limit)));
        let mut stmt = self.tx.db.prepare_cached(&format!(
            "SELECT s.name,f.native_id,f.name,count(DISTINCT a.photo_id) AS photos
             FROM ({shortlist}) f CROSS JOIN asset_facet x ON x.facet_id=f.id
             CROSS JOIN asset a ON a.pk=x.asset_pk LEFT JOIN scope s ON s.id=f.scope_id
             WHERE {copies}
             GROUP BY f.id ORDER BY f.at<>1,photos DESC,f.folded,f.id LIMIT ?"
        ))?;
        let rows = stmt.query_map(params_from_iter(args), |row| {
            Ok(CommonFacet {
                scope: row.get(0)?,
                native: row.get(1)?,
                name: row.get(2)?,
                photos: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn common_albums(&self, readable: u64, word: &str, limit: u32) -> Result<Vec<CommonAlbum>> {
        let titles = self.tx.album_titles(self.criteria.apple_ok, readable)?;
        let mut named = titles
            .into_iter()
            .map(|(id, title)| (id, same_kana(title.trim())))
            .filter(|(_, title)| !title.is_empty() && title.contains(word))
            .collect::<Vec<_>>();
        named.sort_unstable();
        let ids = named.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let (copies, args) = self.copies()?;
        let mut stmt = self.tx.db.prepare_cached(&format!(
            "SELECT b.id,s.provider,s.name,b.native_id,b.title,count(DISTINCT a.photo_id)
             FROM album b JOIN scope s ON s.id=b.scope_id
             JOIN album_member m ON m.album_id=b.id
             JOIN asset a ON a.scope_id=b.scope_id AND a.native_id=m.native_id
             WHERE b.id IN ({}) AND a.photo_id IS NOT NULL AND {copies} GROUP BY b.id",
            list(&ids)
        ))?;
        let mut rows = stmt.query(params_from_iter(args))?;
        let mut found = vec![];
        while let Some(row) = rows.next()? {
            let id = row.get(0)?;
            let at = named.binary_search_by_key(&id, |(id, _)| *id);
            let Some((_, title)) = at.ok().and_then(|at| named.get(at)) else {
                continue;
            };
            let album = CommonAlbum {
                provider: assets::provider(row.get(1)?)?,
                scope: row.get(2)?,
                native: row.get(3)?,
                title: row.get(4)?,
                photos: row.get(5)?,
            };
            let photos = std::cmp::Reverse(album.photos);
            found.push(((!title.starts_with(word), photos, title, id), album));
        }
        found.sort_by_key(|(order, _)| *order);
        found.truncate(limit as usize);
        Ok(found.into_iter().map(|(_, album)| album).collect())
    }
}
