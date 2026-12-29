use crate::operable::{operable, readable_original, selectable};
use rusqlite::{Connection, params};
use suwop_domain::{
    model::Provider,
    operability::{operable, selectable},
};

type Test = std::result::Result<(), Box<dyn std::error::Error>>;

#[test]
fn list_queries_and_the_rule_agree_on_every_combination() -> Test {
    let db = Connection::open_in_memory()?;
    let mut query = db.prepare(concat!(
        "SELECT ",
        operable!("a"),
        ",NOT ",
        operable!("a"),
        " FROM (SELECT ? AS eligible,? AS operate_blocks,? AS duplicate_in_scan) a"
    ))?;
    for eligible in [false, true] {
        for operate_blocks in 0..3 {
            for duplicate in [false, true] {
                let (listed, excluded): (bool, bool) = query
                    .query_row(params![eligible, operate_blocks, duplicate], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
                let expected = operable(eligible, operate_blocks, duplicate);
                assert_eq!(listed, expected);
                assert_eq!(excluded, !expected);
            }
        }
    }
    Ok(())
}

#[test]
fn selection_queries_and_the_rule_agree_on_every_combination() -> Test {
    let db = Connection::open_in_memory()?;
    let mut query = db.prepare(concat!(
        "SELECT ",
        selectable!("a", "s", "?1"),
        ",NOT ",
        selectable!("a", "s", "?1"),
        " FROM (SELECT 1 AS eligible,?2 AS operate_blocks,0 AS duplicate_in_scan) a",
        " JOIN (SELECT ?3 AS provider) s"
    ))?;
    for provider in [Provider::Apple, Provider::Immich, Provider::Amazon] {
        for operate_blocks in 0..2 {
            for apple_open in [false, true] {
                let (listed, excluded): (bool, bool) = query
                    .query_row(params![apple_open, operate_blocks, provider as i64], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
                let expected =
                    selectable(operable(true, operate_blocks, false), provider, apple_open);
                assert_eq!(listed, expected);
                assert_eq!(excluded, !expected);
            }
        }
    }
    Ok(())
}

#[test]
fn an_original_is_readable_only_when_nothing_disqualifies_it() -> Test {
    let db = Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE TABLE scope(provider,name);
         CREATE TABLE fence(provider,scope,native_id,satisfied);
         CREATE TABLE asset(native_id,eligible,operate_blocks,duplicate_in_scan,photo_id,
             inventory_complete,is_offline);
         INSERT INTO scope VALUES(1,'library');
         INSERT INTO asset VALUES('one',1,0,0,7,1,0);",
    )?;
    let readable = || {
        db.query_row(
            concat!(
                "SELECT ",
                readable_original!("a", "s"),
                " FROM asset a JOIN scope s"
            ),
            [],
            |r| r.get::<_, bool>(0),
        )
    };
    assert!(readable()?);
    for (defect, repair) in [
        ("UPDATE asset SET eligible=0", "UPDATE asset SET eligible=1"),
        (
            "UPDATE asset SET operate_blocks=1",
            "UPDATE asset SET operate_blocks=0",
        ),
        (
            "UPDATE asset SET duplicate_in_scan=1",
            "UPDATE asset SET duplicate_in_scan=0",
        ),
        (
            "UPDATE asset SET photo_id=NULL",
            "UPDATE asset SET photo_id=7",
        ),
        (
            "UPDATE asset SET inventory_complete=0",
            "UPDATE asset SET inventory_complete=1",
        ),
        (
            "UPDATE asset SET is_offline=1",
            "UPDATE asset SET is_offline=0",
        ),
        (
            "INSERT INTO fence VALUES(1,'library','one',1)",
            "DELETE FROM fence",
        ),
    ] {
        db.execute(defect, [])?;
        assert!(!readable()?, "{defect}");
        db.execute(repair, [])?;
        assert!(readable()?, "{repair}");
    }
    Ok(())
}
