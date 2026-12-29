//! Explicit, one-shot Apple recovery. No stored job grants network access.
//! The launch option must still be supplied when resuming a checkpoint.
use super::{
    CURSOR, Command, Effect, Event, Fingerprints, Model, Progress, ShellOperation, io, scope,
};
use crate::domain::{AssetKey, hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use suwop_repository::{ChangeSeq, ReadTx, StoreError};

const JOB: &str = "apple.recheckCloud.v1";
const LIMIT: usize = 8192;

#[derive(Serialize, Deserialize)]
struct Job {
    scope: String,
    through: i64,
    targets: Vec<(i64, String)>,
    position: usize,
    #[serde(default)]
    deferred: usize,
    verified: usize,
    failed: usize,
    skipped: usize,
    consecutive: usize,
    attempts: usize,
    session: String,
}

#[derive(Debug, Clone)]
pub struct Reply {
    seq: ChangeSeq,
    key: AssetKey,
    revision: String,
    position: usize,
    result: Fingerprints,
}

fn stamp(key: &AssetKey, revision: &str) -> Result<String, StoreError> {
    Ok(hex(&Sha256::digest(serde_json::to_vec(&(key, revision))?)))
}

impl Job {
    fn freeze(tx: &ReadTx<'_>, apple: &str, through: i64) -> Result<Self, StoreError> {
        let mut targets = vec![];
        let mut after = 0;
        loop {
            let rows = tx.automatic_page(apple, after, through)?;
            if rows.is_empty() {
                break;
            }
            for (pk, key) in rows {
                let a = tx.asset(&key)?.ok_or(StoreError::Stale)?;
                targets.push((pk, stamp(&key, &a.revision)?));
                if targets.len() > LIMIT {
                    return Err(StoreError::Invalid);
                }
                after = pk;
            }
        }
        Ok(Self {
            scope: apple.to_owned(),
            through,
            targets,
            position: 0,
            deferred: 0,
            verified: 0,
            failed: 0,
            skipped: 0,
            consecutive: 0,
            attempts: 0,
            session: String::new(),
        })
    }
    fn current(&self, tx: &ReadTx<'_>) -> Result<Option<(AssetKey, String)>, StoreError> {
        let Some((pk, expected)) = self.targets.get(self.position) else {
            return Ok(None);
        };
        if *pk <= 0 || *pk > self.through {
            return Err(StoreError::Invalid);
        }
        let Some((_, key)) = tx.automatic_page(&self.scope, *pk - 1, *pk)?.pop() else {
            return Ok(None);
        };
        let Some(asset) = tx.asset(&key)? else {
            return Ok(None);
        };
        Ok((stamp(&key, &asset.revision)? == *expected).then_some((key, asset.revision)))
    }
}

pub(crate) fn start(model: &mut Model, through: i64, session: &str) -> Command<Effect, Event> {
    if through <= 0 || session.is_empty() || session.len() > 64 {
        return Command::done();
    }
    let Some(apple) = scope(model) else {
        return Command::done();
    };
    let seq = model.catalog.seq();
    let plan = model.catalog.read(|tx| {
        let existing = tx.kv::<Job>(JOB)?;
        let rev = existing.as_ref().map(|r| r.rev);
        let mut job = if let Some(row) = existing {
            row.value
        } else {
            let Some(pass) = tx.kv::<Progress>(CURSOR)?.and_then(|v| v.value.recheck) else {
                return Ok(None);
            };
            if pass.start_after != 0
                || pass.through != through
                || pass.after != through
                || pass.cloud == 0
            {
                return Ok(None);
            }
            Job::freeze(tx, &apple, through)?
        };
        if job.through != through || job.scope != apple {
            return Ok(None);
        }
        if job.session != session {
            session.clone_into(&mut job.session);
            job.attempts = 0;
            job.consecutive = 0;
            job.deferred = 0;
        }
        if job.consecutive >= 3 || job.attempts >= 3 {
            return Ok(None);
        }
        let from = job.position;
        let mut target = None;
        while job.position < job.targets.len().saturating_sub(job.deferred) {
            if let Some(item) = job.current(tx)? {
                target = Some(item);
                break;
            }
            job.position += 1;
            job.skipped += 1;
            job.attempts = 0;
        }
        // Bound retries even when cancellation prevents a native reply.
        if target.is_some() {
            job.attempts += 1;
        }
        Ok(Some((rev, from, job, target)))
    });
    let Ok(Some((rev, from, job, target))) = plan else {
        return Command::done();
    };
    let mut checkpoint = seq;
    if rev.is_none() || job.position != from || target.is_some() {
        match model.catalog.write(|tx| {
            if model.catalog.seq() != seq {
                return Err(StoreError::Stale);
            }
            tx.put_kv(JOB, &job, rev)
        }) {
            Ok(c) => checkpoint = c.seq,
            Err(e) => {
                model.error = Some(crate::journal_store::failure(&model.access, e));
                return Command::done();
            }
        }
    }
    let Some((key, revision)) = target else {
        return Command::done();
    };
    let position = job.position;
    Command::new(move |ctx| async move {
        let op = ShellOperation::AppleFingerprint {
            keys: vec![key.clone()],
            network: true,
            expected: Some(revision.clone()),
        };
        if let Ok(result) = io(&ctx, op).await {
            ctx.send_event(Event::ScopedCloudFinished {
                reply: Box::new(Reply {
                    seq: checkpoint,
                    key,
                    revision,
                    position,
                    result,
                }),
            });
        }
    })
}

pub(crate) fn finish(model: &mut Model, reply: &Reply) -> Command<Effect, Event> {
    if scope(model).as_ref() != Some(&reply.key.scope)
        || model.catalog.seq() != reply.seq
        || reply.result.visited != usize::from(!reply.result.held)
    {
        return Command::done();
    }
    let result = model.catalog.write(|tx| {
        if model.catalog.seq() != reply.seq {
            return Ok(());
        }
        let Some(mut row) = tx.read().kv::<Job>(JOB)? else {
            return Ok(());
        };
        let job = &mut row.value;
        if job.position != reply.position
            || job.current(&tx.read())? != Some((reply.key.clone(), reply.revision.clone()))
        {
            return Ok(());
        }
        if reply.result.held {
            // A native admission hold has no resource reads. Keep the same
            // target and all prior interrupted attempts.
            job.attempts = job.attempts.saturating_sub(1);
            tx.put_kv(JOB, job, Some(row.rev))?;
            return Ok(());
        }
        if reply.result.deferred {
            // Only an individual oversized original sets deferred. Keep it
            // inside the frozen set, behind the remaining work until relaunch.
            job.targets[job.position..].rotate_left(1);
            job.deferred += 1;
        } else if let [asset] = reply.result.assets.as_slice()
            && asset.key == reply.key
            && asset.revision == reply.revision
            && tx.apply_apple_fingerprints(asset)?
        {
            job.verified += 1;
            job.consecutive = 0;
        } else {
            job.failed += 1;
            job.consecutive += 1;
        }
        job.position += usize::from(!reply.result.deferred);
        job.attempts = 0;
        tx.put_kv(JOB, job, Some(row.rev))?;
        Ok(())
    });
    if let Err(e) = result {
        model.error = Some(crate::journal_store::failure(&model.access, e));
    }
    Command::done()
}
