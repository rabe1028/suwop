use super::{Shown, visible};
use crate::{ReadTx, Result, facets::FacetKind};
use rusqlite::params;

#[derive(Debug, Clone)]
pub struct ShownPerson {
    pub facet: i64,
    pub scope: String,
    pub native: String,
    pub name: String,
    pub shown: Shown,
}

/// The place of a person in the list: people with a name, then those on the most photos.
#[derive(Debug, Clone, Copy)]
pub struct PersonPlace {
    pub is_unnamed: bool,
    pub photos: u32,
    pub facet: i64,
}

impl ReadTx<'_> {
    /// `facets` limits the people to these.
    pub fn people(
        &self,
        current: u64,
        open: bool,
        facets: Option<&[i64]>,
        after: Option<PersonPlace>,
        limit: u32,
    ) -> Result<Vec<ShownPerson>> {
        let chosen = facets.map_or_else(String::new, |facets| {
            let ids = facets.iter().map(i64::to_string).collect::<Vec<_>>();
            format!(" AND f.id IN ({})", ids.join(","))
        });
        // The photo comes from the row that has the maximum.
        let sql = format!(
            "SELECT f.id,s.name,f.native_id,f.name,count(DISTINCT a.photo_id) AS photos,
                    a.photo_id,max(a.captured_at)
             FROM facet f CROSS JOIN asset_facet x ON x.facet_id=f.id
             JOIN asset a ON a.pk=x.asset_pk JOIN scope s ON s.id=a.scope_id
             WHERE f.kind=?1 AND a.photo_id IS NOT NULL{chosen} AND {}
             GROUP BY f.id HAVING (f.name='',-photos,f.id)>(?2,?3,?4)
             ORDER BY f.name='',photos DESC,f.id LIMIT ?5",
            visible(current, open)
        );
        let (unnamed, photos, facet) = after.map_or((-1, 0, 0), |place| {
            (
                i64::from(place.is_unnamed),
                -i64::from(place.photos),
                place.facet,
            )
        });
        Ok(self
            .db
            .prepare_cached(&sql)?
            .query_map(
                params![FacetKind::Person as i64, unnamed, photos, facet, limit],
                |r| {
                    Ok(ShownPerson {
                        facet: r.get(0)?,
                        scope: r.get(1)?,
                        native: r.get(2)?,
                        name: r.get(3)?,
                        shown: Shown {
                            photos: r.get(4)?,
                            cover: r.get(5)?,
                        },
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?)
    }
}
