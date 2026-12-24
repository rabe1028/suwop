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
    deferred: bool,
}

/// Preserve the original v1 checkpoint in place, whichever mode wrote it.
/// Both sweeps advance independently even across permission toggles.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Progress {
    #[serde(flatten)]
    first: Cursor,
    #[serde(default)]
    other: Cursor,
}

impl Progress {
    fn cursor(&mut self, network: bool) -> &mut Cursor {
        if self.first.network == network {
            &mut self.first
        } else {
            &mut self.other
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Fingerprints {
    visited: usize,
    #[serde(default)]
    cloud: usize,
    #[serde(default)]
    failure: i64,
    #[serde(default)]
    deferred: bool,
    pub(crate) assets: Vec<StoredAsset>,
}

#[derive(Debug, Clone)]
pub struct Batch {
    seq: ChangeSeq,
    lane: Lane,
    page: Vec<(i64, AssetKey)>,
    cursor: Cursor,
    reply: Fingerprints,
    now: f64,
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
        && let Some(mut row) = tx.read().kv::<Progress>(CURSOR)?
    {
        let mut dirty = false;
        for cursor in [&mut row.value.first, &mut row.value.other] {
            for &pk in edited {
                // Newly inserted rows above latest already have their own pass.
                if cursor.changed.len() < 128 && pk <= cursor.latest {
                    dirty |= cursor.changed.insert(pk);
                }
            }
        }
        if dirty {
            tx.put_kv(CURSOR, &row.value, Some(row.rev))?;
        }
    }
    Ok(())
}

pub(super) fn scope(model: &Model) -> Option<String> {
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
        let mut progress = tx.kv::<Progress>(CURSOR)?.map_or_default(|v| v.value);
        let mut cursor = std::mem::take(progress.cursor(network));
        // A new capture should not wait for the initial library sweep.
        let latest = tx.latest_apple_pk(&scope)?;
        if cursor.latest == 0 {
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
            let new = tx.automatic_page(&scope, cursor.latest, latest)?;
            if !new.is_empty() {
                return Ok((new, cursor, Lane::New));
            }
        }
        while let Some(pk) = cursor.changed.pop_first() {
            let edits = tx.automatic_page(&scope, pk.saturating_sub(1), pk)?;
            if !edits.is_empty() {
                return Ok((edits, cursor, Lane::Changed));
            }
        }
        let mut keys = tx.automatic_page(&scope, cursor.after, cursor.through)?;
        if keys.is_empty() && (now >= cursor.retry || cursor.retry > now + RETRY_SECONDS) {
            cursor = Cursor {
                latest,
                through: latest,
                network,
                ..Cursor::default()
            };
            keys = tx.automatic_page(&scope, 0, latest)?;
        }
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
                    now,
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
        now,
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
    // A size deferral must not block smaller originals behind it or make
    // a large video wait a day once space returns.
    cursor.deferred |= cursor.network && reply.deferred;
    if matches!(lane, Lane::Sweep) || cursor.deferred {
        cursor.retry = now + if cursor.deferred { 300. } else { RETRY_SECONDS };
    }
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
        let row = tx.read().kv::<Progress>(CURSOR)?;
        let rev = row.as_ref().map(|v| v.rev);
        let mut progress = row.map_or_default(|v| v.value);
        let network = cursor.network;
        *progress.cursor(network) = cursor;
        tx.put_kv(CURSOR, &progress, rev)?;
        Ok(())
    });
    if let Err(error) = result {
        model.error = Some(crate::journal_store::failure(&model.access, error));
    }
    Command::done()
}
