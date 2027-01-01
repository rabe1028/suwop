use super::*;

fn pair() -> StoredAsset {
    let mut a = asset(Provider::Apple, 1);
    a.revision = "nil|nil|2|1|20x30|0|false|r|a|b.jpg|image\ns|a.raw|raw".into();
    a.resources[0].name = "a|b.jpg".into();
    a.resources[0].sha1 = Some("a".repeat(40));
    let mut raw = a.resources[0].clone();
    raw.name = "a.raw".into();
    raw.id = "s".into();
    raw.sha1 = Some("b".repeat(40));
    a.resources.push(raw);
    a
}

fn observation(a: &StoredAsset) -> StoredAsset {
    let mut next = a.clone();
    next.revision = a.revision.replace("|2|", "|3|");
    next.modified_at = Some(3.);
    for part in &mut next.resources {
        part.sha1 = None;
        part.bytes = None;
    }
    next
}

fn scan(c: &Catalog, a: &StoredAsset) -> Test {
    let scope = c.write(|tx| tx.scope(Provider::Apple, &a.key.scope))?.value;
    let scan = c.write(|tx| tx.begin_scan(scope))?.value;
    c.write(|tx| tx.scan_batch(scan, std::slice::from_ref(a), &[]))?;
    c.write(|tx| {
        tx.finish_scan(
            scan,
            &ScanEnd::Full {
                access: ScanAccess::Full,
                scanned_at: 2.,
                token: None,
            },
        )
    })?;
    Ok(())
}

#[test]
fn past_metadata_survives_without_conferring_identity() -> Test {
    let old = pair();
    let c = CatalogFixture::new()
        .snapshot(snapshot(old.clone()))
        .build()?;
    let mut a = observation(&old);
    scan(&c, &a)?;
    assert!(c.read(|tx| tx.past_mark(&a.key))?);
    a.is_favorite = true;
    a.latitude = Some(35.);
    a.longitude = Some(135.);
    a.revision = a
        .revision
        .replace("nil|nil", "35|135")
        .replace("false", "true");
    scan(&c, &a)?;
    assert!(c.read(|tx| tx.past_mark(&a.key))?);
    assert_eq!(c.read(|tx| tx.asset(&a.key))?, Some(a.clone()));
    assert_eq!(
        c.read(|tx| tx.automatic_page("Apple", 0, i64::MAX))?,
        Vec::new()
    );
    assert_eq!(
        c.read(|tx| tx.pending_apple("Apple", 0, i64::MAX))?,
        Vec::new()
    );
    assert_eq!(c.read(|tx| tx.index_page(0))?.len(), 1);
    assert!(!c.write(|tx| tx.apply_apple_fingerprints(&old))?.value);
    a.resources = old.resources;
    assert!(c.write(|tx| tx.apply_apple_fingerprints(&a))?.value);
    assert!(!c.read(|tx| tx.past_mark(&a.key))?);
    Ok(())
}

#[test]
fn past_invalidated_by_inventory_change_or_removal() -> Test {
    for change in 0..7 {
        let old = pair();
        let c = CatalogFixture::new()
            .snapshot(snapshot(old.clone()))
            .build()?;
        let mut a = observation(&old);
        scan(&c, &a)?;
        assert!(c.read(|tx| tx.past_mark(&a.key))?);
        match change {
            0 => a.resources[1].bytes = Some(99),
            1 => a.resources[1].sha1 = Some("c".repeat(40)),
            2 => a.resources.truncate(1),
            3 => a.resources.swap(0, 1),
            4 => a.revision = a.revision.replace("20x30", "40x30"),
            5 => a.revision = "opaque".into(),
            _ => {
                c.write(|tx| tx.remove_assets(std::slice::from_ref(&a.key)))?;
            }
        }
        scan(&c, &a)?;
        assert!(!c.read(|tx| tx.past_mark(&a.key))?);
        assert_eq!(
            c.read(|tx| tx.automatic_page("Apple", 0, i64::MAX))?.len(),
            1
        );
    }
    Ok(())
}

#[test]
fn past_seed_requires_completed_unambiguous_receipt_and_runs_once() -> Test {
    for case in 0..4 {
        let old = pair();
        let a = observation(&old);
        let mut r = receipt(&old, &asset(Provider::Immich, 2));
        if case != 1 {
            r.phase = TransferPhase::Copied;
        }
        if case == 2 {
            r.source[0].resources[1].sha1 = None;
        }
        let mut fixture = CatalogFixture::new().receipt(r.clone());
        if case == 3 {
            r.id = "other".into();
            fixture = fixture.receipt(r);
        }
        let c = fixture.build()?;
        let mut limited = snapshot(a.clone());
        limited.access = ScanAccess::Limited;
        c.write(|tx| tx.fixture_snapshot(&limited))?;
        assert!(!c.read(|tx| tx.past_mark(&a.key))?);
        scan(&c, &a)?;
        assert_eq!(c.read(|tx| tx.past_mark(&a.key))?, case == 0);
        assert!(
            !c.read(|tx| tx.asset(&a.key))?
                .ok_or("missing")?
                .fingerprints_complete()
        );
        c.write(|tx| tx.remove_assets(std::slice::from_ref(&a.key)))?;
        scan(&c, &a)?;
        assert!(!c.read(|tx| tx.past_mark(&a.key))?);
    }
    Ok(())
}

#[test]
fn past_seed_on_unchanged_photokit_token_without_scan() -> Test {
    let old = pair();
    let a = observation(&old);
    let mut r = receipt(&old, &asset(Provider::Immich, 2));
    r.phase = TransferPhase::Copied;
    let c = CatalogFixture::new()
        .snapshot(snapshot(a.clone()))
        .receipt(r)
        .build()?;
    // Simulate a pre-upgrade catalog with a durable token but no session grant.
    let scope = c
        .write(|tx| {
            let scope = tx.scope(Provider::Apple, &a.key.scope)?;
            tx.set_full_access(scope, false)?;
            tx.db
                .execute("DELETE FROM kv WHERE key='apple.pastSeed.v1'", [])?;
            Ok(scope)
        })?
        .value;
    assert!(!c.read(|tx| tx.past_mark(&a.key))?);
    c.write(|tx| tx.set_full_access(scope, true))?;
    assert!(c.read(|tx| tx.past_mark(&a.key))?);
    assert_eq!(c.read(|tx| tx.asset(&a.key))?, Some(a));
    Ok(())
}
