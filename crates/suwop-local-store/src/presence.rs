//! Durable identity survives temporary catalog projection removal.
use crate::{
    Result,
    catalog_rows::{invalid, io_error},
};
use rusqlite::{Connection, params};
use suwop_catalog::model::AssetKey;
use suwop_core::{analysis::AnalysisPresence, app::CatalogFixture};

pub(crate) fn detach_confirmed_removed(tx: &Connection, state: &CatalogFixture) -> Result<()> {
    let mut query = tx.prepare("SELECT j.asset,j.revision,k.json FROM jobs j JOIN analysis_asset_keys k ON k.id=j.asset WHERE j.state='obsolete' AND j.shard IS NOT NULL GROUP BY j.asset,j.revision").map_err(io_error)?;
    let mut rows = query.query([]).map_err(io_error)?;
    let mut presence = None;
    let mut detached = Vec::new();
    while let Some(row) = rows.next().map_err(io_error)? {
        let asset: String = row.get(0).map_err(io_error)?;
        let revision: String = row.get(1).map_err(io_error)?;
        let key: AssetKey =
            serde_json::from_str(&row.get::<_, String>(2).map_err(io_error)?).map_err(invalid)?;
        if presence
            .get_or_insert_with(|| AnalysisPresence::new(state))
            .confirms_removed_revision(&key, &revision)
        {
            detached.push((asset, revision));
        }
    }
    for (asset, revision) in detached {
        tx.execute(
            "UPDATE jobs SET shard=NULL WHERE asset=?1 AND revision=?2 AND state='obsolete'",
            params![asset, revision],
        )
        .map_err(io_error)?;
    }
    Ok(())
}
