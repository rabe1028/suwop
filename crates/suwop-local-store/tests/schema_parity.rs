use rusqlite::{Connection, Params, Row};
use suwop_local_store::Store;

fn rows<T>(
    db: &Connection,
    sql: &str,
    params: impl Params,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    db.prepare(sql)?.query_map(params, read)?.collect()
}

fn user_version(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
}

fn assert_schema_matches(
    fresh: &Connection,
    migrated: &Connection,
    from: i64,
) -> rusqlite::Result<()> {
    let tables = |db| {
        rows(
            db,
            "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name",
            [],
            |row| row.get::<_, String>(0),
        )
    };
    let columns = |db, table: &str| {
        rows(
            db,
            "SELECT name, type, [notnull], dflt_value, pk FROM pragma_table_info(?1) ORDER BY cid",
            [table],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            },
        )
    };
    let indexes = |db, table: &str| {
        rows(
            db,
            "SELECT i.name, i.[unique], i.origin, i.partial, m.sql
             FROM pragma_index_list(?1) i JOIN sqlite_master m ON m.type='index' AND m.name=i.name
             ORDER BY i.name",
            [table],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, bool>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            },
        )
    };
    let index_columns = |db, index: &str| {
        rows(
            db,
            "SELECT cid, name FROM pragma_index_info(?1) ORDER BY seqno",
            [index],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?)),
        )
    };
    let triggers = |db| {
        rows(
            db,
            "SELECT name, tbl_name, sql FROM sqlite_master WHERE type='trigger' ORDER BY name",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
    };

    assert_eq!(
        user_version(migrated)?,
        user_version(fresh)?,
        "v{from} user_version"
    );
    let fresh_tables = tables(fresh)?;
    assert_eq!(tables(migrated)?, fresh_tables, "v{from} tables");
    for table in fresh_tables {
        assert_eq!(
            columns(migrated, &table)?,
            columns(fresh, &table)?,
            "v{from} {table} columns"
        );
        let fresh_indexes = indexes(fresh, &table)?;
        assert_eq!(
            indexes(migrated, &table)?,
            fresh_indexes,
            "v{from} {table} indexes"
        );
        for (index, ..) in fresh_indexes {
            assert_eq!(
                index_columns(migrated, &index)?,
                index_columns(fresh, &index)?,
                "v{from} {table}.{index} columns"
            );
        }
    }
    assert_eq!(triggers(migrated)?, triggers(fresh)?, "v{from} triggers");
    Ok(())
}

#[test]
fn migrated_catalogs_match_fresh_schema() -> Result<(), Box<dyn std::error::Error>> {
    let legacy_steps = [
        include_str!("../src/migration-v2.sql"),
        include_str!("../src/migration-v3.sql"),
        include_str!("../src/migration-v4.sql"),
        include_str!("../src/migration-v5.sql"),
    ];
    let fresh_root = tempfile::tempdir()?;
    drop(Store::open(fresh_root.path())?);
    let fresh = Connection::open(fresh_root.path().join("catalog.sqlite3"))?;
    let current = user_version(&fresh)?;
    assert_eq!(
        usize::try_from(current)?,
        legacy_steps.len() + 2,
        "legacy fixture coverage"
    );

    for (prior_steps, from) in (1..current).enumerate() {
        let root = tempfile::tempdir()?;
        let path = root.path().join("catalog.sqlite3");
        let legacy = Connection::open(&path)?;
        legacy.execute_batch(include_str!("../src/migration-v1.sql"))?;
        for sql in legacy_steps.iter().take(prior_steps) {
            legacy.execute_batch(sql)?;
        }
        assert_eq!(user_version(&legacy)?, from, "legacy fixture version");
        drop(legacy);

        drop(Store::open(root.path()).map_err(|err| format!("migrate v{from}: {err}"))?);
        assert_schema_matches(&fresh, &Connection::open(&path)?, from)?;
    }
    Ok(())
}

#[test]
fn fresh_catalog_keeps_existing_analysis_files() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let analysis = root.path().join("analysis");
    std::fs::create_dir(&analysis)?;
    let file = analysis.join("existing");
    std::fs::write(&file, b"existing analysis data")?;

    drop(Store::open(root.path())?);

    assert_eq!(std::fs::read(file)?, b"existing analysis data");
    Ok(())
}
