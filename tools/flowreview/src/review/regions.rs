use super::run::{Capture, SamplePair};
use serde::Serialize;
use std::collections::BTreeSet;

const CELLS_ACROSS: usize = 50;
const REACH: usize = 2;
const MOST_BOXES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Region {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Region {
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn overlaps(self, other: Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ChangedArea {
    pub width: usize,
    pub height: usize,
    pub pixels: usize,
    pub regions: Vec<Region>,
}

fn connected(mut cells: BTreeSet<(usize, usize)>) -> Vec<Region> {
    let mut regions = Vec::new();
    while let Some(first) = cells.pop_first() {
        let mut pending = vec![first];
        let mut region: Option<Region> = None;
        while let Some((row, column)) = pending.pop() {
            let cell = Region {
                left: column,
                top: row,
                right: column + 1,
                bottom: row + 1,
            };
            region = Some(region.map_or(cell, |region| region.union(cell)));
            for y in row.saturating_sub(REACH)..=row + REACH {
                for x in column.saturating_sub(REACH)..=column + REACH {
                    if cells.remove(&(y, x)) {
                        pending.push((y, x));
                    }
                }
            }
        }
        regions.extend(region);
    }
    regions
}

fn without_overlaps(regions: Vec<Region>) -> Vec<Region> {
    let mut separate: Vec<Region> = Vec::new();
    for mut region in regions {
        while let Some(i) = separate.iter().position(|other| other.overlaps(region)) {
            region = region.union(separate.swap_remove(i));
        }
        separate.push(region);
    }
    if separate.len() > MOST_BOXES {
        separate = separate
            .into_iter()
            .reduce(Region::union)
            .into_iter()
            .collect();
    }
    separate.sort_by_key(|region| (region.top, region.left));
    separate
}

fn area(pair: &SamplePair, tolerance: u8) -> ChangedArea {
    let (width, height) = (pair.width, pair.height);
    let channels = pair.left.len() / (width * height);
    let cell = width.div_ceil(CELLS_ACROSS).max(1);
    let mut cells = BTreeSet::new();
    let mut pixels = 0;
    for (i, (left, right)) in pair
        .left
        .chunks_exact(channels)
        .zip(pair.right.chunks_exact(channels))
        .enumerate()
    {
        if left
            .iter()
            .zip(right)
            .any(|(a, b)| a.abs_diff(*b) > tolerance)
        {
            pixels += 1;
            cells.insert((i / width / cell, i % width / cell));
        }
    }
    let regions = without_overlaps(connected(cells))
        .into_iter()
        .map(|region| Region {
            left: region.left * cell,
            top: region.top * cell,
            right: (region.right * cell).min(width),
            bottom: (region.bottom * cell).min(height),
        })
        .collect();
    ChangedArea {
        width,
        height,
        pixels,
        regions,
    }
}

// Not an error when a screenshot cannot be decoded: outlines only guide the eye, and the status is already decided.
pub(super) fn changed_area(base: &Capture, head: &Capture, tolerance: u8) -> Option<ChangedArea> {
    if base.digest == head.digest {
        return None;
    }
    let pair = base.sample_pair(head).ok()??;
    Some(area(&pair, tolerance))
}
