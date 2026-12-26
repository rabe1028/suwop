use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write;

pub const NODE_WIDTH: i64 = 150;
pub const NODE_HEIGHT: i64 = 300;
const COLUMNS: usize = 5;
const COLUMN_GAP: i64 = 112;
const ROW_GAP: i64 = 28;
const LANE_HEIGHT: i64 = 24;
const MARGIN: i64 = 16;
const SIDE_MARGIN: i64 = 48;

#[derive(Debug, Serialize)]
pub struct Node {
    pub id: usize,
    pub rank: usize,
    pub x: i64,
    pub y: i64,
}

#[derive(Debug, Serialize)]
pub struct Link {
    pub id: usize,
    pub from: usize,
    pub to: usize,
    pub arc: bool,
    pub path: String,
    pub label_x: i64,
    pub label_y: i64,
}

#[derive(Debug, Serialize)]
pub struct Layout {
    pub width: i64,
    pub height: i64,
    pub nodes: BTreeMap<usize, Node>,
    pub links: Vec<Link>,
}

fn distance(
    nodes: &BTreeSet<usize>,
    entries: &[usize],
    outgoing: &BTreeMap<usize, Vec<usize>>,
) -> BTreeMap<usize, usize> {
    let mut queue: VecDeque<_> = entries
        .iter()
        .filter(|id| nodes.contains(id))
        .map(|&id| (id, 0))
        .collect();
    let mut ranks = BTreeMap::new();
    loop {
        while let Some((id, depth)) = queue.pop_front() {
            if let std::collections::btree_map::Entry::Vacant(slot) = ranks.entry(id) {
                slot.insert(depth);
                queue.extend(
                    outgoing
                        .get(&id)
                        .into_iter()
                        .flatten()
                        .map(|&to| (to, depth + 1)),
                );
            }
        }
        let Some(&next) = nodes.iter().find(|id| !ranks.contains_key(id)) else {
            break;
        };
        queue.push_back((next, 0));
    }
    ranks
}

fn levels(
    ranks: &BTreeMap<usize, usize>,
    neighbors: &BTreeMap<usize, BTreeSet<usize>>,
) -> Vec<Vec<usize>> {
    let mut rows = vec![Vec::new(); ranks.values().max().map_or(0, |r| r + 1)];
    for (&id, &rank) in ranks {
        rows[rank].push(id);
    }
    let mut positions: BTreeMap<_, _> = rows
        .iter()
        .flat_map(|row| row.iter().copied().enumerate().map(|(i, id)| (id, i)))
        .collect();
    for sweep in 0..4 {
        for offset in 0..rows.len() {
            let forward = sweep % 2 == 0;
            let rank = if forward {
                offset
            } else {
                rows.len() - 1 - offset
            };
            let row = &mut rows[rank];
            let average = |id: &usize| {
                let mut sum = 0u128;
                let mut count = 0u128;
                for other in neighbors.get(id).into_iter().flatten() {
                    if (forward && ranks[other] < rank) || (!forward && ranks[other] > rank) {
                        sum += positions[other] as u128;
                        count += 1;
                    }
                }
                if count == 0 {
                    (positions[id] as u128, 1)
                } else {
                    (sum, count)
                }
            };
            row.sort_by(|a, b| {
                let (sa, na) = average(a);
                let (sb, nb) = average(b);
                (sa * nb).cmp(&(sb * na))
            });
            for (i, &id) in row.iter().enumerate() {
                positions.insert(id, i);
            }
        }
    }
    rows
}

fn number(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX / 1024)
}

fn routed(points: &[(i64, i64)]) -> String {
    let mut path = String::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        let command = if i == 0 { 'M' } else { 'L' };
        let _ = write!(path, "{command} {x} {y} ");
    }
    path.trim_end().to_owned()
}

#[must_use]
pub fn layout(nodes: &[usize], entries: &[usize], edges: &[(usize, usize, usize)]) -> Layout {
    let mut ids: BTreeSet<_> = nodes.iter().copied().collect();
    let mut outgoing = BTreeMap::<_, Vec<_>>::new();
    let mut neighbors = BTreeMap::<_, BTreeSet<_>>::new();
    let mut totals = BTreeMap::new();
    for &(_, from, to) in edges {
        ids.extend([from, to]);
        outgoing.entry(from).or_default().push(to);
        neighbors.entry(from).or_default().insert(to);
        neighbors.entry(to).or_default().insert(from);
        *totals.entry((from, to)).or_insert(0i64) += 1;
    }
    let ranks = distance(&ids, entries, &outgoing);
    let columns = levels(&ranks, &neighbors);
    let direct = |from: &usize, to: &usize| {
        ranks[to] == ranks[from] + 1 && ranks[to] / COLUMNS == ranks[from] / COLUMNS
    };
    let mut lanes = vec![0; columns.len().div_ceil(COLUMNS)];
    for (_, from, to) in edges.iter().filter(|(_, from, to)| !direct(from, to)) {
        lanes[ranks[from].min(ranks[to]) / COLUMNS] += 1;
    }
    let mut bands = Vec::new();
    let mut top = MARGIN;
    for (band, columns) in columns.chunks(COLUMNS).enumerate() {
        let rows = number(columns.iter().map(Vec::len).max().unwrap_or(0));
        let bottom = top + rows * (NODE_HEIGHT + ROW_GAP);
        bands.push((top, bottom));
        top = bottom + lanes[band] * LANE_HEIGHT + ROW_GAP;
    }
    let widest = number(columns.len().clamp(1, COLUMNS));
    let mut graph = Layout {
        width: widest * NODE_WIDTH + (widest - 1) * COLUMN_GAP + 2 * SIDE_MARGIN,
        height: top,
        nodes: BTreeMap::new(),
        links: Vec::new(),
    };
    for (rank, column) in columns.iter().enumerate() {
        for (row, &id) in column.iter().enumerate() {
            let x =
                SIDE_MARGIN + NODE_WIDTH / 2 + number(rank % COLUMNS) * (NODE_WIDTH + COLUMN_GAP);
            let y =
                bands[rank / COLUMNS].0 + NODE_HEIGHT / 2 + number(row) * (NODE_HEIGHT + ROW_GAP);
            graph.nodes.insert(id, Node { id, rank, x, y });
        }
    }
    let mut parallel = BTreeMap::new();
    let mut used = vec![0; bands.len()];
    for &(id, from, to) in edges {
        let (a, b) = (&graph.nodes[&from], &graph.nodes[&to]);
        let (start, end) = (a.x + NODE_WIDTH / 2, b.x - NODE_WIDTH / 2);
        let arc = !direct(&from, &to);
        let (path, label_x, label_y) = if arc {
            let band = a.rank.min(b.rank) / COLUMNS;
            let lane = used[band];
            used[band] += 1;
            let y = bands[band].1 + lane * LANE_HEIGHT;
            let inset = 14 + lane % 4 * 6;
            let (exit, enter) = (a.y + 48 + lane % 4 * 10, b.y + 48 + lane % 4 * 10);
            (
                routed(&[
                    (start, exit),
                    (start + inset, exit),
                    (start + inset, y),
                    (end - inset, y),
                    (end - inset, enter),
                    (end, enter),
                ]),
                i64::midpoint(start, end),
                y,
            )
        } else {
            let n = parallel.entry((from, to)).or_insert(0i64);
            let gaps = totals[&(from, to)] - 1;
            let step = 64.min(200 / gaps.max(1));
            let shift = (-40).min(-step * gaps / 2) + *n * step;
            *n += 1;
            let mid = i64::midpoint(start, end);
            let (ay, by) = (a.y + shift, b.y + shift);
            (
                format!("M {start} {ay} C {mid} {ay} {mid} {by} {end} {by}"),
                mid,
                i64::midpoint(ay, by),
            )
        };
        graph.links.push(Link {
            id,
            from,
            to,
            arc,
            path,
            label_x,
            label_y,
        });
    }
    graph
}
