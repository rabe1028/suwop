mod fixture {
    use crate::domain::{AssetKey, Provider};
    use crate::immich_live_writes::{
        Alias, Batch, Dependency, Direction, Edge, Fact, Forward, Intent, Media, Outcome,
        Placement, Resource, Role, Selection, Step,
    };

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }
    fn key(n: u32) -> AssetKey {
        AssetKey {
            provider: Provider::Immich,
            scope: "owner-scope".into(),
            asset_id: id(n),
        }
    }
    fn fact(n: u32, placement: Placement) -> Fact {
        Fact {
            key: key(n),
            owner_id: id(9_000),
            media: if n == 3 { Media::Video } else { Media::Image },
            checksum: "a".repeat(40),
            revision: format!("revision-{n}-initial"),
            placement,
            forward: if n == 3 {
                Forward::Unlinked
            } else {
                Forward::Linked(key(3))
            },
            unstacked: true,
            offline: false,
            trashed: false,
        }
    }
    pub(super) fn batch(shared: bool, offset: u32) -> Result<Batch, String> {
        let mut resources = Vec::new();
        let mut selections = Vec::new();
        let mut edges = Vec::new();
        let mut aliases = Vec::new();
        let mut dependencies = Vec::new();
        let parents: &[u32] = if shared { &[1, 2] } else { &[1] };
        for &n in parents {
            resources.push(Resource {
                id: id(offset + 10 + n),
                initial: fact(
                    n,
                    if n == 1 {
                        Placement::Timeline
                    } else {
                        Placement::Archive
                    },
                ),
                initial_albums: vec![id(7_999 + n)],
                destination: Placement::Locked,
                step_id: Some(id(offset + 20 + n)),
            });
            selections.push(Selection {
                id: id(offset + 30 + n),
                parent: key(n),
            });
            edges.push(Edge {
                id: id(offset + 40 + n),
                selection_id: id(offset + 30 + n),
                parent_resource: id(offset + 10 + n),
                motion_resource: id(offset + 13),
            });
            for (role, resource_id, alias_id) in [
                (Role::Parent, id(offset + 10 + n), id(offset + 49 + 2 * n)),
                (Role::Motion, id(offset + 13), id(offset + 50 + 2 * n)),
            ] {
                aliases.push(Alias {
                    id: alias_id,
                    edge_id: id(offset + 40 + n),
                    role,
                    resource_id,
                    destination: Placement::Locked,
                });
            }
            dependencies.push(Dependency {
                before: id(offset + 20 + n),
                after: id(offset + 23),
            });
        }
        resources.push(Resource {
            id: id(offset + 13),
            initial: fact(3, Placement::Hidden),
            initial_albums: vec![id(8_002)],
            destination: Placement::Locked,
            step_id: Some(id(offset + 23)),
        });
        let mut steps: Vec<_> = resources
            .iter()
            .map(|r| {
                Ok(Step {
                    id: r.step_id.clone().ok_or("step")?,
                    resource_id: r.id.clone(),
                    outcome: Outcome::NotStarted,
                })
            })
            .collect::<Result<_, String>>()?;
        steps[0].outcome = Outcome::Unknown {
            attempt_id: id(offset + 201),
            accepted: None,
        };
        let mut intent = Intent {
            encoding_version: 1,
            owner_id: id(9_000),
            scope: "owner-scope".into(),
            direction: Direction::Lock,
            selections,
            resources,
            edges,
            aliases,
            observed_additional_parents: vec![key(4)],
            shared_reference_limitations_acknowledged: true,
            dependencies,
            ordered_step_ids: steps.iter().map(|s| s.id.clone()).collect(),
            supersedes: vec![],
            digest: String::new(),
        };
        intent.digest = crate::immich_live_writes::intent_digest(&intent)?;
        Ok(Batch {
            format_version: 1,
            id: id(offset + 101),
            intent,
            steps,
            latest_observations: vec![],
        })
    }
}
use super::*;
#[test]
fn live_attempt_is_durable_and_stale_writers_stop() -> Result<(), Box<dyn std::error::Error>> {
    let c = Catalog::open_temp()?;
    let writer = Journal::open(c.clone())?;
    let stale = Journal::open(c.clone())?;
    let before = writer.read()?;
    let mut next = before.clone();
    let batch = fixture::batch(false, 0)?;
    next.immich_live_operations.push(batch.clone());
    assert!(writer.save(&before, &next).is_ok());
    assert_eq!(
        c.read(|tx| tx.journal::<Batch>(&batch.id))?
            .map(|r| r.value),
        Some(batch)
    );
    assert!(stale.read().is_err());
    assert!(stale.save(&before, &next).is_err());
    c.recover_open()?;
    assert!(writer.read().is_err());
    assert_eq!(
        Journal::open(c)?.read()?.immich_live_operations,
        next.immich_live_operations
    );
    Ok(())
}

type Test = Result<(), Box<dyn std::error::Error>>;

fn attempt(
    fault: suwop_repository::fixture::UnknownCommit,
    authorized: bool,
    landed: bool,
) -> Test {
    let c = Catalog::open_temp()?;
    let writer = Journal::open(c.clone())?;
    let before = writer.read()?;
    let mut next = before.clone();
    let batch = fixture::batch(false, 0)?;
    next.immich_live_operations.push(batch.clone());
    c.unknown_commit(fault)?;
    assert_eq!(writer.save(&before, &next).is_ok(), authorized);
    assert_eq!(
        c.read(|tx| tx.journal::<Batch>(&batch.id))?.is_some(),
        landed
    );
    Ok(())
}

#[test]
fn live_missing_commit_does_not_authorize_a_provider_call() -> Test {
    attempt(
        suwop_repository::fixture::UnknownCommit::Missing,
        false,
        false,
    )
}

#[test]
fn live_same_phase_and_revision_from_another_attempt_cannot_authorize() -> Test {
    attempt(
        suwop_repository::fixture::UnknownCommit::OtherAttempt,
        false,
        true,
    )
}

#[test]
fn live_lost_ack_only_authorizes_the_exact_landed_attempt() -> Test {
    attempt(suwop_repository::fixture::UnknownCommit::Landed, true, true)
}

#[test]
fn live_unreadable_commit_keeps_the_original_unknown_without_replay() -> Test {
    use suwop_repository::{fixture::lose_settlement, journal::JournalFamily};
    let c = Catalog::open_temp()?;
    let writer = Journal::open(c.clone())?;
    let before = writer.read()?;
    let mut next = before.clone();
    next.immich_live_operations.push(fixture::batch(true, 0)?);
    lose_settlement(&c, JournalFamily::Live, 1);
    assert!(
        writer
            .save(&before, &next)
            .is_err_and(|failure| failure.uncertain)
    );
    assert!(writer.read().is_err());
    c.recover_open()?;
    assert_eq!(
        Journal::open(c)?.read()?.immich_live_operations,
        next.immich_live_operations
    );
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
fn live_write_preserves_an_intervening_metadata_intent() -> Test {
    let c = Catalog::open_temp()?;
    let writer = Journal::open(c.clone())?;
    let before = writer.read()?;
    let mut next = before.clone();
    next.immich_live_operations.push(fixture::batch(false, 0)?);
    let record = crate::synthetic::generate(246, 20)
        .metadata_operations
        .remove(0);
    c.persist_stage(&record, None)?.authorize(&record)?;
    assert!(writer.save(&before, &next).is_ok());
    let saved = c
        .read(|tx| tx.journal::<crate::metadata::MetadataRecord>(&record.id))?
        .ok_or("metadata missing")?;
    assert_eq!(
        serde_json::to_value(saved.value)?,
        serde_json::to_value(record)?
    );
    Ok(())
}
