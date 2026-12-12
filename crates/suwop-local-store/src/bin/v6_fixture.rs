use std::{io::Write, path::PathBuf};
use suwop_core::{display_catalog, synthetic};
use suwop_local_store::Store;

fn main() -> Result<(), &'static str> {
    const USAGE: &str = "Usage: v6_fixture --assets N --seed S --out DIR";
    let mut args = std::env::args_os().skip(1);
    let (mut assets, mut seed, mut out) = (None, None, None);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.to_str() {
            Some("--assets") if assets.is_none() => {
                assets = Some(value.to_str().ok_or(USAGE)?.parse().map_err(|_| USAGE)?);
            }
            Some("--seed") if seed.is_none() => {
                seed = Some(value.to_str().ok_or(USAGE)?.parse().map_err(|_| USAGE)?);
            }
            Some("--out") if out.is_none() => out = Some(PathBuf::from(value)),
            _ => return Err(USAGE),
        }
    }
    let (assets, seed, out) = (assets.ok_or(USAGE)?, seed.ok_or(USAGE)?, out.ok_or(USAGE)?);
    if out.exists()
        && std::fs::read_dir(&out)
            .map_err(|_| "Cannot inspect output directory")?
            .next()
            .is_some()
    {
        return Err("Use an empty output directory");
    }
    let state = synthetic::generate(seed, assets);
    Store::open(&out)
        .and_then(|mut store| store.persist(&state))
        .map_err(|_| "Cannot persist fixture")?;
    let photos = display_catalog::photos(&synthetic::eligible(&state), &state.receipts).len();
    writeln!(
        std::io::stdout(),
        "assets={assets} photos={photos} receipts={}",
        state.receipts.len()
    )
    .map_err(|_| "Cannot write counts")
}
