use super::{
    super::{ReadTx, Result, SessionSnapshot, StoreError, masks},
    RecordGroup, RecordGroupSummary, covers,
};
use suwop_repository::organization::{Area, MapGrid};

/// The finest cells are about ten metres wide.
const FINEST: u8 = 22;
const CELL_LIMIT: u32 = 400;
/// About one kilometre.
const NEARBY: f64 = 0.01;

/// Groups the photos in this part of a map into at most 400 cells. The cells keep
/// their edges while the map moves, and split or join when its scale doubles or halves.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoMap {
    pub latitude: f64,
    pub longitude: f64,
    pub latitude_span: f64,
    pub longitude_span: f64,
    /// How many groups fit next to each other.
    pub across: u8,
}

fn step(level: u8) -> f64 {
    360. / f64::from(1_u32 << level)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn index(value: f64) -> u32 {
    value as u32
}

fn wrapped(longitude: f64) -> f64 {
    (longitude + 180.).rem_euclid(360.) - 180.
}

pub(super) fn cell(level: u8, row: u32, column: u32) -> Option<Area> {
    if !(1..=FINEST).contains(&level) || column >= 1 << level || row > 1 << (level - 1) {
        return None;
    }
    let step = step(level);
    let south = f64::from(row) * step - 90.;
    let west = f64::from(column) * step - 180.;
    Some(Area {
        south,
        west,
        north: south + step,
        east: west + step,
    })
}

pub(super) fn around(latitude: f64, longitude: f64) -> Option<Area> {
    if !(-90.0..=90.).contains(&latitude) || !(-180.0..=180.).contains(&longitude) {
        return None;
    }
    let narrow = latitude.to_radians().cos().max(0.01);
    let width = NEARBY / narrow;
    Some(Area {
        south: latitude - NEARBY,
        west: wrapped(longitude - width),
        north: latitude + NEARBY,
        east: wrapped(longitude + width),
    })
}

impl PhotoMap {
    fn valid(&self) -> bool {
        (-90.0..=90.).contains(&self.latitude)
            && (-180.0..=180.).contains(&self.longitude)
            && self.latitude_span > 0.
            && self.latitude_span.is_finite()
            && self.longitude_span > 0.
            && self.longitude_span.is_finite()
            && (1..=20).contains(&self.across)
    }

    fn level(&self) -> u8 {
        let mut level = FINEST;
        while level > 1 && self.longitude_span / step(level) > f64::from(self.across) {
            level -= 1;
        }
        while level > 1 && self.cells(level) > CELL_LIMIT {
            level -= 1;
        }
        level
    }

    fn cells(&self, level: u8) -> u32 {
        let grid = self.grid(level);
        (grid.last_row - grid.first_row + 1).saturating_mul(grid.columns)
    }

    fn grid(&self, level: u8) -> MapGrid {
        let step = step(level);
        let around = 1 << level;
        let row = |latitude: f64| index((latitude.clamp(-90., 90.) + 90.) / step);
        let west = wrapped(self.longitude - self.longitude_span.min(360.) / 2.) + 180.;
        let first_column = index(west / step) % around;
        let columns = index(west / step + self.longitude_span.min(360.) / step) + 1;
        MapGrid {
            step,
            first_row: row(self.latitude - self.latitude_span / 2.),
            last_row: row(self.latitude + self.latitude_span / 2.),
            first_column,
            columns: (columns - index(west / step)).min(around),
            around,
        }
    }

    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<RecordGroupSummary>> {
        if !self.valid() {
            return Err(StoreError::Invalid);
        }
        let level = self.level();
        let clusters = tx.map_clusters(masks(tx, s)?.0, s.apple_ok, &self.grid(level))?;
        let covers = covers(tx, s, clusters.iter().map(|cluster| cluster.cover))?;
        Ok(clusters
            .into_iter()
            .map(|cluster| RecordGroupSummary {
                group: RecordGroup::MapCell {
                    level,
                    row: cluster.row,
                    column: cluster.column,
                },
                count: cluster.photos,
                latitude: Some(cluster.latitude),
                longitude: Some(cluster.longitude),
                cover: covers.get(&cluster.cover).cloned(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(longitude: f64, latitude_span: f64, longitude_span: f64, across: u8) -> PhotoMap {
        PhotoMap {
            latitude: 35.,
            longitude,
            latitude_span,
            longitude_span,
            across,
        }
    }

    #[test]
    fn cells_keep_their_edges_while_the_map_moves() {
        let here = map(139., 2., 1., 6);
        let moved = map(139.4, 2., 1., 6);
        assert_eq!(here.level(), moved.level());
        assert!(here.longitude_span / step(here.level()) <= 6.);
        assert!(here.longitude_span / step(here.level() + 1) > 6.);
    }

    #[test]
    fn a_window_never_asks_for_more_cells_than_the_limit() {
        for latitude_span in [0.000_1, 1., 180., 1e9] {
            for longitude_span in [0.000_1, 1., 360., 1e9] {
                let map = map(0., latitude_span, longitude_span, 20);
                assert!(map.cells(map.level()) <= CELL_LIMIT);
            }
        }
        let tall = map(0., 180., 0.01, 20);
        assert!(tall.longitude_span / step(tall.level()) < 1.);
    }

    #[test]
    fn columns_continue_past_the_date_line() {
        let crossing = map(179.9, 1., 1., 4);
        let grid = crossing.grid(crossing.level());
        assert!(grid.first_column + grid.columns > grid.around);
        let world = map(0., 180., 360., 8);
        let grid = world.grid(world.level());
        assert_eq!(grid.columns, grid.around);
    }

    #[test]
    fn impossible_cells_and_coordinates_are_rejected() {
        assert!(cell(3, 0, 8).is_none() && cell(0, 0, 0).is_none() && cell(23, 0, 0).is_none());
        assert!(cell(3, 4, 7).is_some());
        assert!(around(91., 0.).is_none() && around(f64::NAN, 0.).is_none());
        assert!(!map(0., f64::NAN, 1., 4).valid() && !map(0., 1., 1., 0).valid());
    }

    #[test]
    fn nearby_reaches_across_the_date_line() {
        let area = around(0., 179.999);
        assert!(area.is_some_and(|area| area.west > area.east));
    }
}
