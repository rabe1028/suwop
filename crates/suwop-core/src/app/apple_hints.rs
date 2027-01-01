//! Optional macOS observations. Never write checksums, presence, unions or receipts.
//! Rebuild the scoped, unique manifest before displaying a cached hint.
use super::{Command, Effect, Event, Model, Provider, ScanAccess, ShellOperation, io};
use crate::{
    domain::{AssetKey, ImmichStackState, ResourceRole, StoredAsset, hex},
    session::SessionSnapshot,
    transport::{OrdinaryContentAuthorization, OrdinaryContentPurpose},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use suwop_repository::model::ImmichVisibility;
use suwop_repository::{ChangeSeq, ReadTx, StoreError};

type Result<T> = std::result::Result<T, StoreError>;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct HintProgress {
    pub scope: String,
    pub after: i64,
    pub visited: u32,
    pub matched: u32,
    #[serde(default)]
    pub deferred: u32,
    #[serde(default)]
    pub consecutive_failures: u32,
    pub finished: bool,
}

#[derive(Serialize, Debug)]
struct Part {
    resource: String,
    remote: AssetKey,
    revision: String,
    sha1: String,
    bytes: u64,
}
#[derive(Serialize, Debug)]
struct Plan {
    key: AssetKey,
    revision: String,
    parts: Vec<Part>,
}
fn digest(value: &impl Serialize) -> Result<String> {
    Ok(hex(&Sha256::digest(serde_json::to_vec(value)?)))
}
fn cursor(scope: &str) -> String {
    format!("apple.hints.v1.{scope}")
}
fn cache(scope: &str, key: &AssetKey) -> Result<String> {
    Ok(format!("apple.hint.v1.{}", digest(&(scope, key))?))
}

fn granted(s: &SessionSnapshot, provider: Provider, scope: &str) -> bool {
    s.ready
        && s.roster
            .iter()
            .any(|(p, name, access)| *p == provider && name == scope && *access == ScanAccess::Full)
}
pub(crate) fn progress(tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<Option<HintProgress>> {
    let Some((scope, _)) = &s.immich else {
        return Ok(None);
    };
    if !granted(s, Provider::Immich, scope) {
        return Ok(None);
    }
    let mut p = tx
        .kv::<HintProgress>(&cursor(scope))?
        .map_or_default(|r| r.value);
    p.scope.clone_from(scope);
    Ok(Some(p))
}

fn coherent(remotes: &[StoredAsset]) -> bool {
    match remotes {
        [one] => {
            one.immich_stack == ImmichStackState::Unstacked && one.immich_stack_membership.is_none()
        }
        [a, b] => {
            a.key != b.key
                && a.immich_stack == ImmichStackState::Stacked
                && b.immich_stack == ImmichStackState::Stacked
                && a.immich_stack_membership == b.immich_stack_membership
                && a.immich_stack_membership.as_ref().is_some_and(|m| {
                    !m.id.is_empty()
                        && m.asset_count == 2
                        && remotes.iter().any(|r| r.key.asset_id == m.primary_asset_id)
                })
        }
        _ => false,
    }
}

fn plan(tx: &ReadTx<'_>, a: &StoredAsset, scope: &str) -> Result<Option<Plan>> {
    use ResourceRole::{Image, RawImage, Video};
    let mut parts = vec![];
    let mut remotes = vec![];
    let roles: Vec<_> = a.originals().map(|r| r.role).collect();
    if !matches!(
        roles.as_slice(),
        [Image | RawImage | Video] | [Image, RawImage] | [RawImage, Image]
    ) || a.fingerprints_complete()
        || !a.content_visible()
    {
        return Ok(None);
    }
    for r in a.originals() {
        if r.name.is_empty()
            || tx
                .hint_member(Provider::Apple, &a.key.scope, r)?
                .is_none_or(|x| x.key != a.key)
        {
            return Ok(None);
        }
        let Some(b) = tx.hint_member(Provider::Immich, scope, r)? else {
            return Ok(None);
        };
        if !matches!(
            b.immich_visibility,
            Some(ImmichVisibility::Timeline | ImmichVisibility::Archive)
        ) || b.originals().count() != 1
            || crate::immich::valid_id(&b.key.asset_id).is_err()
        {
            return Ok(None);
        }
        let Some(remote) = b.originals().next() else {
            return Ok(None);
        };
        let (Some(sha1), Some(bytes)) = (&remote.sha1, remote.bytes) else {
            return Ok(None);
        };
        if remote.id != b.key.asset_id
            || bytes == 0
            || bytes > i64::MAX.cast_unsigned()
            || r.bytes.is_some_and(|n| n != bytes)
            || r.sha1.as_ref().is_some_and(|hash| hash != sha1)
        {
            return Ok(None);
        }
        parts.push(Part {
            resource: r.id.clone(),
            remote: b.key.clone(),
            revision: b.revision.clone(),
            sha1: sha1.clone(),
            bytes,
        });
        remotes.push(b);
    }
    Ok(coherent(&remotes).then(|| Plan {
        key: a.key.clone(),
        revision: a.revision.clone(),
        parts,
    }))
}

pub(crate) fn shown(
    tx: &ReadTx<'_>,
    s: &SessionSnapshot,
    asset: Option<&StoredAsset>,
) -> Result<bool> {
    let (Some(a), Some((scope, _))) = (asset, &s.immich) else {
        return Ok(false);
    };
    if a.key.provider != Provider::Apple
        || !granted(s, Provider::Apple, &a.key.scope)
        || !granted(s, Provider::Immich, scope)
    {
        return Ok(false);
    }
    let Some(saved) = tx.kv::<String>(&cache(scope, &a.key)?)? else {
        return Ok(false);
    };
    let Some(plan) = plan(tx, a, scope)? else {
        return Ok(false);
    };
    Ok(saved.value == digest(&plan)?)
}

#[derive(Debug, Clone)]
pub struct Completion {
    seq: ChangeSeq,
    generations: [u64; 5],
    scope: String,
    progress: HintProgress,
    observation: Option<(String, String)>,
}

fn next(
    tx: &ReadTx<'_>,
    apple: &str,
    scope: &str,
    progress: &mut HintProgress,
) -> Result<Option<Plan>> {
    if progress.finished {
        *progress = HintProgress {
            scope: scope.into(),
            ..HintProgress::default()
        };
    }
    let page = tx.pending_apple(apple, progress.after, tx.latest_apple_pk(apple)?)?;
    progress.finished = page.is_empty();
    for (pk, key) in page {
        progress.after = pk;
        progress.visited += 1;
        let Some(a) = tx.asset(&key)? else { continue };
        let Some(plan) = plan(tx, &a, scope)? else {
            continue;
        };
        let signature = digest(&plan)?;
        if tx
            .kv::<String>(&cache(scope, &key)?)?
            .is_some_and(|v| v.value == signature)
        {
            progress.matched += 1;
            continue;
        }
        return Ok(Some(plan));
    }
    Ok(None)
}

// A server rejection contains no data from which a hint could be issued.
#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    Rejected { status: u16 },
    Observed(Observation),
}

#[derive(Deserialize)]
struct Observation {
    apple: String,
    remote: String,
    sha1: String,
    bytes: u64,
}
impl Observation {
    fn matches(&self, part: &Part) -> bool {
        use base64::{Engine, engine::general_purpose};
        self.bytes == part.bytes
            && self.sha1 == part.sha1
            && self.apple == self.remote
            && self.apple.len() == 28
            && [general_purpose::STANDARD, general_purpose::URL_SAFE]
                .iter()
                .any(|e| e.decode(&self.apple).is_ok_and(|v| v.len() == 21))
    }
}

pub(super) fn start(model: &mut Model, expected_scope: &str) -> Command<Effect, Event> {
    let Some(apple) = super::auto_index::scope(model) else {
        return Command::done();
    };
    let Some(mut session) = model.session.clone() else {
        return Command::done();
    };
    if session.scope != expected_scope {
        return Command::done();
    }
    let snapshot = SessionSnapshot::from_model(model);
    let seq = model.catalog.seq();
    let Ok(Some((progress, job))) = model.catalog.read(|tx| {
        let Some(mut p) = progress(tx, &snapshot)? else {
            return Ok(None);
        };
        let job = next(tx, &apple, &session.scope, &mut p)?;
        Ok(Some((p, job)))
    }) else {
        return Command::done();
    };
    let mut result = Completion {
        seq,
        generations: snapshot.generations,
        scope: session.scope.clone(),
        progress,
        observation: None,
    };
    let Some(plan) = job else {
        return finish(model, result);
    };
    let revision = super::ordinary_revision(Some(&session.scope), snapshot.generations[0]);
    Command::new(move |ctx| async move {
        let mut matched = true;
        let mut downloaded = false;
        let mut deferred = false;
        for part in &plan.parts {
            session.ordinary_content_context = Some(OrdinaryContentAuthorization {
                source_keys: vec![plan.key.clone(), part.remote.clone()],
                expected_revision: revision.clone(),
                purpose: OrdinaryContentPurpose::Read,
            });
            let request = session.request(
                &format!("assets/{}/original?edited=false", part.remote.asset_id),
                "GET",
                None,
            );
            if request.ordinary_content_authorization.is_none() {
                return;
            }
            let op = ShellOperation::AppleHint {
                key: plan.key.clone(),
                revision: plan.revision.clone(),
                resource: part.resource.clone(),
                bytes: part.bytes,
                request: Box::new(request),
            };
            let Ok(reply) = io::<Option<Reply>>(&ctx, op).await else {
                return;
            };
            match reply {
                Some(Reply::Rejected {
                    status: 404 | 410 | 500,
                }) if result.progress.consecutive_failures < 2 => {
                    // One broken original must not block the rest of this pass.
                    // Stop at the third consecutive rejection in case the server
                    // itself is down. Never cache any part of a deferred group.
                    deferred = true;
                    matched = false;
                    break;
                }
                Some(Reply::Rejected { .. }) => return,
                Some(Reply::Observed(value)) => {
                    downloaded = true;
                    if value.matches(part) {
                        continue;
                    }
                }
                None => {}
            }
            matched = false;
            break;
        }
        if deferred {
            result.progress.deferred += 1;
            result.progress.consecutive_failures += 1;
        } else if downloaded {
            result.progress.consecutive_failures = 0;
        }
        if matched && let (Ok(k), Ok(v)) = (cache(&result.scope, &plan.key), digest(&plan)) {
            result.observation = Some((k, v));
            result.progress.matched += 1;
        }
        ctx.send_event(Event::AppleHinted {
            result: Box::new(result),
        });
    })
}

pub(super) fn finish(model: &mut Model, result: Completion) -> Command<Effect, Event> {
    let snapshot = SessionSnapshot::from_model(model);
    if super::auto_index::scope(model).is_none()
        || model.catalog.seq() != result.seq
        || snapshot.generations != result.generations
        || snapshot
            .immich
            .as_ref()
            .is_none_or(|(scope, _)| *scope != result.scope)
        || !granted(&snapshot, Provider::Immich, &result.scope)
    {
        return Command::done();
    }
    let saved = model.catalog.write(|tx| {
        if model.catalog.seq() != result.seq {
            return Err(StoreError::Stale);
        }
        if let Some((key, value)) = result.observation {
            let rev = tx.read().kv::<String>(&key)?.map(|r| r.rev);
            tx.put_kv(&key, &value, rev)?;
        }
        let key = cursor(&result.scope);
        let rev = tx.read().kv::<HintProgress>(&key)?.map(|r| r.rev);
        tx.put_kv(&key, &result.progress, rev)?;
        Ok(())
    });
    if let Err(error) = saved {
        model.error = Some(crate::journal_store::failure(&model.access, error));
    }
    Command::done()
}
