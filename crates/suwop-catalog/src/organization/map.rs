use super::{cell_rows, visible};
use crate::{ReadTx, Result};
use std::collections::{BTreeMap, HashSet};

/// Square cells of `step` degrees, counted from the south pole and the date line.
#[derive(Debug, Clone, Copy)]
pub struct MapGrid {
    pub step: f64,
    pub first_row: u32,
    pub last_row: u32,
    pub first_column: u32,
    /// The columns continue past the date line.
    pub columns: u32,
    pub around: u32,
}

#[derive(Debug, Clone)]
pub struct MapCluster {
    pub row: u32,
    pub column: u32,
    pub photos: u32,
    /// Center of the photos, which is inside the cell.
    pub latitude: f64,
    pub longitude: f64,
    pub cover: i64,
}

#[derive(Default)]
struct Gathered {
    photos: HashSet<i64>,
    latitudes: f64,
    longitudes: f64,
    newest: Option<(f64, i64)>,
}

impl MapGrid {
    fn column(&self, longitude: f64) -> Option<u32> {
        let column = index((longitude + 180.) / self.step) % self.around;
        let distance = (column + self.around - self.first_column) % self.around;
        (distance < self.columns).then_some(column)
    }

    fn row(&self, latitude: f64) -> Option<u32> {
        let row = index((latitude + 90.) / self.step);
        (self.first_row..=self.last_row)
            .contains(&row)
            .then_some(row)
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn index(value: f64) -> u32 {
    value as u32
}

impl Gathered {
    fn add(&mut self, photo: i64, captured_at: Option<f64>, latitude: f64, longitude: f64) {
        if self.photos.insert(photo) {
            self.latitudes += latitude;
            self.longitudes += longitude;
        }
        let candidate = (captured_at.unwrap_or(f64::MIN), photo);
        if self.newest.is_none_or(|newest| candidate > newest) {
            self.newest = Some(candidate);
        }
    }

    fn cluster(self, row: u32, column: u32) -> Option<MapCluster> {
        let photos = u32::try_from(self.photos.len()).ok()?;
        Some(MapCluster {
            row,
            column,
            photos,
            latitude: self.latitudes / f64::from(photos),
            longitude: self.longitudes / f64::from(photos),
            cover: self.newest?.1,
        })
    }
}

impl ReadTx<'_> {
    pub fn map_clusters(
        &self,
        current: u64,
        open: bool,
        grid: &MapGrid,
    ) -> Result<Vec<MapCluster>> {
        let south = f64::from(grid.first_row) * grid.step - 90.;
        let north = f64::from(grid.last_row + 1) * grid.step - 90.;
        let sql = format!(
            "SELECT a.photo_id,a.captured_at,a.latitude,a.longitude
             FROM asset a INDEXED BY asset_geo JOIN scope s ON s.id=a.scope_id
             WHERE a.geo_cell BETWEEN ? AND ? AND a.photo_id IS NOT NULL AND {}",
            visible(current, open)
        );
        let mut stmt = self.db.prepare_cached(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(cell_rows(south, north)))?;
        let mut cells: BTreeMap<(u32, u32), Gathered> = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let latitude = row.get(2)?;
            let mut longitude: f64 = row.get(3)?;
            if longitude >= 180. {
                longitude -= 360.;
            }
            if let (Some(line), Some(column)) = (grid.row(latitude), grid.column(longitude)) {
                cells.entry((line, column)).or_default().add(
                    row.get(0)?,
                    row.get(1)?,
                    latitude,
                    longitude,
                );
            }
        }
        Ok(cells
            .into_iter()
            .filter_map(|((row, column), gathered)| gathered.cluster(row, column))
            .collect())
    }
}
