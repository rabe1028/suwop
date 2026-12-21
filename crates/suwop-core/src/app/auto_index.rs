//! One opportunistic read per tick. Never claim the foreground workflow or
//! the scan cursor. A foreground commit invalidates the entire native reply.
use super::{Command, Effect, Event, Gate, Model, Provider, ScanAccess, ShellOperation, io};
use crate::domain::{AssetKey, StoredAsset};
use suwop_catalog::{ChangeSeq, StoreError, WriteTx};

const CURSOR: &str = "apple.index.v1";
const RETRY_SECONDS: f64 = 24. * 3600.;

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Cursor {
    latest: i64,
    through: i64,
    changed: std::collections::BTreeSet<i64>,
    visited: usize,
    cloud: usize,
    verified: usize,
    failure: i64,
    after: i64,
    network: bool,
    retry: f64,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Fingerprints {
    visited: usize,
    #[serde(default)]
    cloud: usize,
    #[serde(default)]
    failure: i64,
    pub(crate) assets: Vec<StoredAsset>,
}

#[derive(Debug, Clone)]
pub struct Batch {
    seq: ChangeSeq,
    lane: Lane,
    page: Vec<(i64, AssetKey)>,
    cursor: Cursor,
    reply: Fingerprints,
}

#[derive(Debug, Clone, Copy)]
enum Lane {
    New,
    Changed,
    Sweep,
}

/// Remember edits anywhere in the existing inventory. Never rewind a long
/// cloud-only prefix for one edit. Overflow is covered by the next sweep.
pub(crate) fn changed(tx: &mut WriteTx<'_>, edited: &[i64]) -> Result<(), StoreError> {
    if !edited.is_empty()
        && let Some(mut row) = tx.read().kv::<Cursor>(CURSOR)?
    {
        let cursor = &mut row.value;
        let before = cursor.changed.len();
        for &pk in edited {
            // An earlier copy or manual verification can be ahead of the sweep.
            // Newly inserted rows above latest already have their own pass.
            if cursor.changed.len() < 128 && pk <= cursor.latest {
                cursor.changed.insert(pk);
            }
        }
        if before != cursor.changed.len() {
            tx.put_kv(CURSOR, cursor, Some(row.rev))?;
        }
    }
    Ok(())
}

fn scope(model: &Model) -> Option<String> {
    if !model.ready
        || model.busy
        || !model.access.apple_idle()
        || model.write_gate().blocks(Gate::LibraryWorkflow)
    {
        return None;
    }
    crate::session::SessionSnapshot::from_model(model)
        .roster
        .iter()
        .find_map(|(provider, name, grant)| {
            (*provider == Provider::Apple && *grant == ScanAccess::Full).then(|| name.clone())
        })
}

pub(super) fn start(model: &Model, network: bool, now: f64) -> Command<Effect, Event> {
    let Some(scope) = scope(model) else {
        return Command::done();
    };
    let seq = model.catalog.seq();
    let page = model.catalog.read(|tx| {
        let mut cursor = tx.kv::<Cursor>(CURSOR)?.map_or_default(|v| v.value);
        // A new capture should not wait for the initial library sweep.
        let latest = tx.latest_apple_pk(&scope)?;
        if cursor.latest == 0 || (network && !cursor.network) {
            cursor = Cursor {
                latest,
                through: latest,
                ..Cursor::default()
            };
        }
        if cursor.through == 0 {
            cursor.through = cursor.latest;
        }
        cursor.network = network;
        if latest > cursor.latest {
            let new = tx.pending_apple(&scope, cursor.latest, latest)?;
            if !new.is_empty() {
                return Ok((new, cursor, Lane::New));
            }
        }
        while let Some(pk) = cursor.changed.pop_first() {
            let edits = tx.pending_apple(&scope, pk.saturating_sub(1), pk)?;
            if !edits.is_empty() {
                return Ok((edits, cursor, Lane::Changed));
            }
        }
        let mut keys = tx.pending_apple(&scope, cursor.after, cursor.through)?;
        if keys.is_empty() && (now >= cursor.retry || cursor.retry > now + RETRY_SECONDS) {
            cursor = Cursor {
                latest,
                through: latest,
                network,
                ..Cursor::default()
            };
            keys = tx.pending_apple(&scope, 0, latest)?;
        }
        cursor.retry = now + RETRY_SECONDS;
        Ok((keys, cursor, Lane::Sweep))
    });
    let Ok((mut page, cursor, lane)) = page else {
        return Command::done();
    };
    if page.is_empty() {
        return Command::done();
    }
    // Each iCloud fetch can generate a persistent change notification.
    // Commit before the next download can invalidate a completed prefix.
    if network {
        page.truncate(1);
    }
    let keys = page.iter().map(|(_, key)| key.clone()).collect();
    Command::new(move |ctx| async move {
        if let Ok(reply) = io(&ctx, ShellOperation::AppleFingerprint { keys, network }).await {
            ctx.send_event(Event::AutoIndexed {
                batch: Batch {
                    seq,
                    lane,
                    page,
                    cursor,
                    reply,
                },
            });
        }
    })
}

pub(super) fn finish(model: &mut Model, batch: Batch) -> Command<Effect, Event> {
    let Batch {
        seq,
        lane,
        page,
        mut cursor,
        reply,
    } = batch;
    let Some(visited @ [.., (last, key)]) = page.get(..reply.visited) else {
        return Command::done();
    };
    if scope(model).as_ref() != Some(&key.scope) || model.catalog.seq() != seq {
        return Command::done();
    }
    match lane {
        Lane::New => cursor.latest = *last,
        Lane::Changed => {}
        Lane::Sweep => cursor.after = *last,
    }
    cursor.visited += visited.len();
    cursor.cloud += reply.cloud.min(visited.len());
    cursor.failure = reply.failure;
    let result = model.catalog.write(|tx| {
        if model.catalog.seq() != seq {
            return Ok(());
        }
        for asset in reply.assets {
            if visited.iter().any(|(_, key)| key == &asset.key) {
                cursor.verified += usize::from(tx.apply_apple_fingerprints(&asset)?);
            }
        }
        // Advance even for cloud-only originals. Cancellation or a rollback
        // leaves both the cursor and all checksums at their previous commit.
        let rev = tx.read().kv::<Cursor>(CURSOR)?.map(|v| v.rev);
        tx.put_kv(CURSOR, &cursor, rev)?;
        Ok(())
    });
    if let Err(error) = result {
        model.error = Some(crate::journal_store::failure(&model.access, error));
    }
    Command::done()
}
