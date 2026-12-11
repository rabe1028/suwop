use std::path::Path;

pub fn write_blob(root: &Path, raw: &str) -> rusqlite::Result<rusqlite::Connection> {
    let db = rusqlite::Connection::open(root.join("catalog.sqlite3"))?;
    for migration in [
        include_str!("../../src/migration-v1.sql"),
        include_str!("../../src/migration-v2.sql"),
        include_str!("../../src/migration-v3.sql"),
        include_str!("../../src/migration-v4.sql"),
        include_str!("../../src/migration-v5.sql"),
    ] {
        db.execute_batch(migration)?;
    }
    db.execute("INSERT INTO library_state VALUES(1,?1)", [raw])?;
    Ok(db)
}
