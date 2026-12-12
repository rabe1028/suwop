use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf};
use suwop_core::{
    app::CatalogFixture,
    display_catalog,
    domain::{Provider, ResourceRole},
    synthetic,
};
use suwop_local_store::Store;

fn main() -> Result<(), &'static str> {
    let mut args = std::env::args_os().skip(1);
    let mut path = PathBuf::from(args.next().ok_or("Usage: closure_census PATH")?);
    if args.next().is_some() {
        return Err("Usage: closure_census PATH");
    }
    if path.is_dir() {
        path.push("catalog.sqlite3");
    }
    let state = Store::read_v6(&path).map_err(|_| "Cannot read v6 catalog")?;
    serde_json::to_writer(std::io::stdout(), &census(&state)).map_err(|_| "Cannot write report")
}

#[derive(Ord, PartialOrd, Eq, PartialEq)]
enum Key<'a> {
    Checksum(String),
    Receipt(&'a str),
    Stack(&'a str, &'a str),
    Name(String, u64, bool),
}
impl Key<'_> {
    fn kind(&self) -> &'static str {
        match self {
            Self::Checksum(_) => "checksum",
            Self::Receipt(_) => "receipt",
            Self::Stack(..) => "stack",
            Self::Name(..) => "name_instant",
        }
    }
}

struct Components {
    parent: Vec<usize>,
    sizes: Vec<usize>,
}
impl Components {
    fn root(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (mut x, mut y) = (self.root(a), self.root(b));
        if x == y {
            return;
        }
        if self.sizes[x] < self.sizes[y] {
            std::mem::swap(&mut x, &mut y);
        }
        self.parent[y] = x;
        self.sizes[x] += self.sizes[y];
        self.sizes[y] = 0;
    }
}

fn census(state: &CatalogFixture) -> Value {
    let photos = display_catalog::photos(&synthetic::eligible(state), &state.receipts);
    let n = photos.iter().map(|p| p.assets.len()).sum::<usize>();
    let mut sets = Components {
        parent: (0..n).collect(),
        sizes: vec![1; n],
    };
    let mut indices = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut links = vec![];
    let mut offset = 0;
    for photo in &photos {
        for (i, a) in photo.assets.iter().enumerate() {
            let index = offset + i;
            sets.join(offset, index);
            indices.insert(&a.key, index);
            let mut keys = Vec::new();
            keys.extend(a.checksums().into_iter().map(Key::Checksum));
            if a.key.provider == Provider::Immich
                && let Some(stack) = &a.immich_stack_membership
            {
                keys.push(Key::Stack(&a.key.scope, &stack.id));
            }
            if let Some(date) = a.captured_at.filter(|d| d.is_finite()) {
                for r in a.originals().filter(|r| {
                    matches!(r.role, ResourceRole::Image | ResourceRole::RawImage)
                        && !r.name.is_empty()
                }) {
                    keys.push(Key::Name(
                        r.name.to_lowercase(),
                        date.to_bits(),
                        r.role == ResourceRole::RawImage,
                    ));
                }
            }
            keys.sort_unstable();
            keys.dedup();
            for key in keys {
                let kind = key.kind();
                if let Some(other) = owners.insert(key, index) {
                    sets.join(index, other);
                    links.push((index, kind));
                }
            }
        }
        offset += photo.assets.len();
    }
    for receipt in &state.receipts {
        for member in receipt.source.iter().chain(&receipt.destination) {
            if let Some(&i) = indices.get(&member.key) {
                let key = Key::Receipt(&receipt.id);
                let kind = key.kind();
                if let Some(other) = owners.insert(key, i)
                    && other != i
                {
                    sets.join(i, other);
                    links.push((i, kind));
                }
            }
        }
    }
    let mut sizes: Vec<_> = sets.sizes.iter().copied().filter(|&s| s > 0).collect();
    sizes.sort_unstable();
    let percentile = |per_mille: usize| {
        sizes
            .get((per_mille * sizes.len()).div_ceil(1000).saturating_sub(1))
            .copied()
            .unwrap_or_default()
    };
    let max = percentile(1000);
    let mut counts = BTreeMap::new();
    for (i, kind) in links {
        let root = sets.root(i);
        if sets.sizes[root] == max {
            *counts.entry(kind).or_insert(0usize) += 1;
        }
    }
    let drivers: Vec<_> = counts
        .iter()
        .filter(|(_, v)| Some(*v) == counts.values().max())
        .map(|(k, _)| k)
        .collect();
    json!({"photos":photos.len(),"eligible_assets":n,"closures":sizes.len(),"max":max,"p50":percentile(500),"p99":percentile(990),"p99.9":percentile(999),
        "above_1000":sizes.iter().filter(|&&s|s>1000).count(),"above_5000":sizes.iter().filter(|&&s|s>5000).count(),
        "largest_closure_links":counts,"drivers":drivers})
}

#[cfg(test)]
mod tests {
    use super::*;
    use suwop_core::domain::ResourceRole;

    fn library(count: usize) -> CatalogFixture {
        let mut state = synthetic::generate(0, 1);
        let assets = &mut state.snapshots[0].assets;
        let mut a = assets[0].clone();
        a.resources[0].sha1 = None;
        *assets = (0..count)
            .map(|i| {
                a.key.asset_id = i.to_string();
                a.resources[0].name = if i % 2 == 0 { "photo" } else { "PHOTO" }.into();
                a.clone()
            })
            .collect();
        state
    }
    #[test]
    fn ambiguous_names_connect_six_thousand_distinct_photos() {
        let mut state = library(6002);
        state.snapshots[0].assets[6000].captured_at = Some(0.);
        state.snapshots[0].assets[6001].resources[0].role = ResourceRole::RawImage;
        let report = census(&state);
        assert_eq!(report["photos"], 6002);
        assert_eq!(report["closures"], 3);
        assert_eq!(report["p50"], 1);
        for key in ["p99", "p99.9", "max"] {
            assert_eq!(report[key], 6000);
        }
        assert_eq!(report["above_1000"], 1);
        assert_eq!(report["above_5000"], 1);
        assert_eq!(report["drivers"], json!(["name_instant"]));
    }
    #[test]
    fn distinct_dates_leave_singletons() {
        let mut state = library(100);
        for (a, date) in state.snapshots[0].assets.iter_mut().zip(0..) {
            a.captured_at = Some(f64::from(date));
        }
        let report = census(&state);
        assert_eq!(report["closures"], 100);
        assert_eq!(report["max"], 1);
        assert_eq!(report["above_1000"], 0);
        assert_eq!(report["above_5000"], 0);
        assert_eq!(report["drivers"], json!([]));
    }
    #[test]
    fn copying_receipt_bridges_disjoint_checksum_and_name_groups() {
        let mut state = library(4);
        let assets = &mut state.snapshots[0].assets;
        for (a, date) in assets.iter_mut().take(2).zip(0..) {
            a.captured_at = Some(f64::from(date));
            a.resources[0].sha1 = Some("a".repeat(40));
        }
        let mut receipt = synthetic::generate(246, 20).receipts.remove(0);
        receipt.source = vec![assets[1].clone()];
        receipt.destination = vec![assets[2].clone()];
        state.receipts.push(receipt);
        let report = census(&state);
        assert_eq!(report["photos"], 3);
        assert_eq!(report["max"], 4);
        assert_eq!(
            report["largest_closure_links"],
            json!({"checksum":1,"receipt":1,"name_instant":1})
        );
    }

    #[test]
    fn both_readers_recover_the_generated_catalog() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("catalog.sqlite3");
        let state = synthetic::generate(246, 500);
        Store::open(dir.path())?.persist(&state)?;
        let bytes = std::fs::read(&path)?;
        let read = Store::read_v6(&path)?;
        assert_eq!(bytes, std::fs::read(&path)?);
        let app = Store::open(dir.path())?.read()?.ok_or("missing fixture")?;
        for recovered in [read, app] {
            assert_eq!(
                serde_json::to_value(&state)?,
                serde_json::to_value(recovered)?
            );
        }
        Ok(())
    }
}
