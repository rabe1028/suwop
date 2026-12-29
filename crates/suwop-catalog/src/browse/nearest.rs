use super::Browse;
use crate::{Result, StoreError, assets, model::AssetKey};
use rusqlite::{Params, params};
use std::collections::HashSet;

/// Up to this many photos, reading only their vectors is faster than ranking
/// every vector and discarding photos outside the window.
const NARROW: usize = 2048;

struct Query {
    generation: i64,
    unit: Vec<f32>,
}

struct Ranked {
    distance: f32,
    job: i64,
}

impl Query {
    fn rank(&self, stmt: &mut rusqlite::Statement<'_>, params: impl Params) -> Result<Vec<Ranked>> {
        let mut rows = stmt.query(params)?;
        let mut ranked = vec![];
        while let Some(row) = rows.next()? {
            let codes = row.get_ref(2)?.as_blob().map_err(|_| StoreError::Storage)?;
            if codes.len() != self.unit.len() {
                return Err(StoreError::Storage);
            }
            let dot = self
                .unit
                .iter()
                .zip(codes)
                .map(|(x, code)| x * f32::from(code.cast_signed()))
                .sum::<f32>();
            let distance = 2. - 2. * dot * row.get::<_, f32>(1)?;
            if !distance.is_finite() {
                return Err(StoreError::Storage);
            }
            ranked.push(Ranked {
                distance,
                job: row.get(0)?,
            });
        }
        Ok(ranked)
    }
}

impl Browse<'_> {
    pub fn nearest(
        &self,
        key: &str,
        vector: &[f32],
        limit: u32,
    ) -> Result<Vec<(AssetKey, f32, i64)>> {
        if !(1..=100).contains(&limit) {
            return Err(StoreError::Invalid);
        }
        let query = self.query(key, vector)?;
        let window = self.window()?;
        let mut ranked = match &window {
            Some(photos) if photos.len() <= NARROW => self.rank_photos(&query, photos)?,
            _ => self.rank_all(&query)?,
        };
        ranked.sort_unstable_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then_with(|| a.job.cmp(&b.job))
        });
        self.first_shown(&ranked, window.as_ref(), limit as usize)
    }

    fn query(&self, key: &str, vector: &[f32]) -> Result<Query> {
        let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !(1..=4096).contains(&vector.len()) || !norm.is_finite() || norm == 0. {
            return Err(StoreError::Invalid);
        }
        let (generation, dimensions): (i64, u32) = self.tx.db.query_row(
            "SELECT active,json_extract(json,'$.dimensions') FROM models WHERE id=? AND active IS NOT NULL",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if dimensions as usize != vector.len() {
            return Err(StoreError::Invalid);
        }
        Ok(Query {
            generation,
            unit: vector.iter().map(|x| x / norm).collect(),
        })
    }

    fn window(&self) -> Result<Option<HashSet<i64>>> {
        if self.criteria.apple_ok && self.criteria.unfiltered() {
            return Ok(None);
        }
        let mut photos = HashSet::new();
        self.visit(None, true, |_, seek| {
            photos.insert(seek.id);
            true
        })?;
        Ok(Some(photos))
    }

    fn rank_all(&self, query: &Query) -> Result<Vec<Ranked>> {
        let mut stmt = self.tx.db.prepare_cached(
            "SELECT j.id,v.scale,v.codes FROM jobs j
             JOIN index_vectors v ON v.job=j.id AND v.shard=j.shard
             WHERE j.generation=? AND j.state='done'",
        )?;
        query.rank(&mut stmt, [query.generation])
    }

    fn rank_photos(&self, query: &Query, photos: &HashSet<i64>) -> Result<Vec<Ranked>> {
        let mut stmt = self.tx.db.prepare_cached(
            "SELECT j.id,v.scale,v.codes FROM asset a INDEXED BY asset_photo
             CROSS JOIN jobs j INDEXED BY jobs_asset ON j.asset=a.analysis_id AND j.revision=a.analysis_revision
             CROSS JOIN index_vectors v ON v.job=j.id AND v.shard=j.shard
             WHERE a.photo_id=? AND a.analysis_ready AND j.generation=? AND j.state='done'",
        )?;
        let mut ranked = vec![];
        for photo in photos {
            ranked.append(&mut query.rank(&mut stmt, params![photo, query.generation])?);
        }
        Ok(ranked)
    }

    fn first_shown(
        &self,
        ranked: &[Ranked],
        window: Option<&HashSet<i64>>,
        limit: usize,
    ) -> Result<Vec<(AssetKey, f32, i64)>> {
        let mut shown = Vec::with_capacity(limit);
        let mut lookup = self.tx.db.prepare_cached(
            "SELECT s.provider,s.name,a.native_id,a.photo_id FROM jobs j JOIN shards h ON h.id=j.shard
             CROSS JOIN asset a INDEXED BY asset_analysis ON a.analysis_id=j.asset AND a.analysis_revision=j.revision
             JOIN scope s ON a.scope_id=s.id
             WHERE j.id=? AND h.state='ready' AND a.analysis_ready AND a.photo_id IS NOT NULL
             AND (? OR s.provider<>0 OR EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk))",
        )?;
        for Ranked { distance, job } in ranked {
            if shown.len() == limit {
                break;
            }
            let mut rows = lookup.query(params![job, self.criteria.apple_ok])?;
            let Some(row) = rows.next()? else {
                continue;
            };
            let photo = row.get(3)?;
            if window.is_none_or(|photos| photos.contains(&photo)) {
                let key = AssetKey {
                    provider: assets::provider(row.get(0)?)?,
                    scope: row.get(1)?,
                    asset_id: row.get(2)?,
                };
                shown.push((key, *distance, photo));
            }
        }
        Ok(shown)
    }
}
