use std::io::Write;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report = suwop_ffi::catalog_perf::run(&std::env::args().nth(1).ok_or("missing count")?)?;
    writeln!(std::io::stdout(), "{report}")?;
    if report.get("core_start_asset_rows").is_some() {
        return Ok(());
    }
    if report["integrity"] != true
        || report["rebuild"] != true
        || report["largest_closure"].as_u64().is_none_or(|v| v > 5000)
    {
        return Err("verification failed".into());
    }
    Ok(())
}
