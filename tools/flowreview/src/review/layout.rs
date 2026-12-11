use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const NODE_WIDTH: i64 = 184;
pub const NODE_HEIGHT: i64 = 64;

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
    let rows = levels(&ranks, &neighbors);
    let columns = number(rows.iter().map(Vec::len).max().unwrap_or(1));
    let span = NODE_WIDTH + 80;
    let parallel_padding = totals.values().max().map_or(0, |count| (count - 1) * 58);
    let width = span * columns + 40 + 2 * parallel_padding;
    let mut graph = Layout {
        width,
        height: 166 * number(rows.len()) + 40,
        nodes: BTreeMap::new(),
        links: Vec::new(),
    };
    for (rank, row) in rows.iter().enumerate() {
        for (i, &id) in row.iter().enumerate() {
            let x = (width - (number(row.len()) - 1) * span) / 2 + number(i) * span;
            graph.nodes.insert(
                id,
                Node {
                    id,
                    rank,
                    x,
                    y: 70 + 166 * number(rank),
                },
            );
        }
    }
    let mut parallel = BTreeMap::new();
    let mut back_lane = 0;
    for &(id, from, to) in edges {
        let a = &graph.nodes[&from];
        let b = &graph.nodes[&to];
        let arc = b.rank <= a.rank;
        let ax = a.x;
        let bx = b.x;
        let ay = a.y;
        let by = b.y;
        let (path, label_x, label_y) = if arc {
            let lane = width + 56 + back_lane * 124;
            back_lane += 1;
            graph.width = lane + 72;
            let start = ay + NODE_HEIGHT / 2;
            let end = by - NODE_HEIGHT / 2;
            let lower_radius = (lane - ax) / 2;
            let upper_radius = (lane - bx) / 2;
            (
                format!(
                    "M {ax} {start} A {lower_radius} 32 0 0 0 {lane} {start} V {end} A {upper_radius} 32 0 0 0 {bx} {end}"
                ),
                lane,
                i64::midpoint(ay, by),
            )
        } else {
            let n = parallel.entry((from, to)).or_insert(0i64);
            let shift = (2 * *n - totals[&(from, to)] + 1) * 58;
            *n += 1;
            let start = ay + NODE_HEIGHT / 2;
            let end = by - NODE_HEIGHT / 2;
            let mid = i64::midpoint(start, end);
            let center = i64::midpoint(ax, bx);
            (
                format!(
                    "M {ax} {start} C {} {mid} {} {mid} {bx} {end}",
                    ax + shift,
                    bx + shift
                ),
                center + 3 * shift / 4,
                mid,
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
