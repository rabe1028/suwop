//! Account-scoped copy planning. A fingerprint hint or filename never proves
//! that a destination original exists. Only verified receipts suppress retries.
use super::{
    AssetKey, GalleryDestinationKey as Target, Provider, ReadTx, Result, SessionSnapshot,
    StoreError, StoredAsset, TransferPhase,
};
use crate::domain::{ImmichStackState, ResourceRole, ScanAccess};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CopyMode {
    Off,
    NewOnly,
    IncludeExisting,
    RawGaps,
    RawThenNew,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CopyStatus {
    pub destination: Target,
    pub mode: CopyMode,
    pub copied: u32,
    pub skipped: u32,
    pub paused: bool,
    pub available: bool,
    pub next: Option<AssetKey>,
    pub advance: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RawGap {
    pub source: AssetKey,
    pub jpeg: AssetKey,
    #[serde(default)]
    pub resume_raw: Option<AssetKey>,
    pub name: String,
    pub bytes: u64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RawGapSearch {
    pub destination: Target,
    pub search: String,
    pub after: i64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RawGapPage {
    pub gaps: Vec<RawGap>,
    pub more: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Rule {
    pub apple: String,
    pub target: Target,
    pub mode: CopyMode,
    pub after: i64,
    // Freeze the old library at opt-in, even over app restarts.
    #[serde(default)]
    pub raw_through: Option<i64>,
    #[serde(default)]
    pub interruptions: u8,
    pub copied: u32,
    pub skipped: u32,
    pub paused: bool,
}
pub(crate) const CONFIG: &str = "apple.copy.v1";
pub(crate) fn rules(tx: &ReadTx<'_>) -> Result<Vec<Rule>> {
    Ok(tx
        .kv::<Vec<Rule>>(CONFIG)?
        .map_or_else(Vec::new, |r| r.value))
}

pub(crate) fn full(s: &SessionSnapshot, apple: &str, target: &Target) -> bool {
    let has = |p, name: &str| {
        s.roster.iter().any(|(provider, scope, access)| {
            *provider == p && scope == name && *access == ScanAccess::Full
        })
    };
    s.ready
        && !s.gate.library_blocked
        && target.provider != Provider::Apple
        && has(Provider::Apple, apple)
        && has(target.provider, &target.scope)
}

pub(crate) fn source_ok(tx: &ReadTx<'_>, a: &StoredAsset) -> Result<bool> {
    Ok(a.key.provider == Provider::Apple
        && a.content_visible()
        && a.inventory_complete
        && !a.is_offline
        && tx.visible_id(&a.key, true)?.is_some()
        && tx.can_operate(&a.key, true)?
        && tx.fences(std::slice::from_ref(&a.key))?.is_empty())
}

pub(crate) fn gap(tx: &ReadTx<'_>, a: &StoredAsset, target: &Target) -> Result<Option<RawGap>> {
    inspect(tx, a, target, false)
}

pub(crate) fn manual_gap(
    tx: &ReadTx<'_>,
    a: &StoredAsset,
    target: &Target,
) -> Result<Option<RawGap>> {
    let row = inspect(tx, a, target, true)?;
    if row.as_ref().is_some_and(|g| g.resume_raw.is_none()) && held(tx, a, target)? {
        return Ok(None);
    }
    Ok(row)
}

fn inspect(
    tx: &ReadTx<'_>,
    a: &StoredAsset,
    target: &Target,
    manual: bool,
) -> Result<Option<RawGap>> {
    if target.provider != Provider::Immich
        || !a.fingerprints_complete()
        || a.originals().count() != 2
        || !source_ok(tx, a)?
    {
        return Ok(None);
    }
    let Some(image) = a.originals().find(|r| {
        r.role == ResourceRole::Image
            && r.name.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "jpe")
            })
    }) else {
        return Ok(None);
    };
    let Some(raw) = a.originals().find(|r| r.role == ResourceRole::RawImage) else {
        return Ok(None);
    };
    let (Some(j), Some(r), Some(bytes)) = (&image.sha1, &raw.sha1, raw.bytes) else {
        return Ok(None);
    };
    let matches = tx.original_matches(target.provider, &target.scope, j)?;
    let [remote] = matches.as_slice() else {
        return Ok(None);
    };
    if bytes == 0
        || remote.immich_stack != ImmichStackState::Unstacked
        || remote.immich_visibility != Some(suwop_catalog::model::ImmichVisibility::Timeline)
        || !remote.fingerprints_complete()
        || remote.originals().count() != 1
        || !remote.originals().any(|x| {
            x.role == ResourceRole::Image && x.sha1 == image.sha1 && x.bytes == image.bytes
        })
        || !tx.can_operate(&remote.key, true)?
        || tx.visible_id(&remote.key, true)?.is_none()
        || !tx.fences(std::slice::from_ref(&remote.key))?.is_empty()
        || tx
            .original_matches(Provider::Apple, &a.key.scope, j)?
            .iter()
            .any(|other| other.key != a.key)
    {
        return Ok(None);
    }
    let raw_matches = tx.original_matches(target.provider, &target.scope, r)?;
    let resume_raw = match raw_matches.as_slice() {
        [] => None,
        [member]
            if manual
                && member.key != remote.key
                && member.immich_stack == ImmichStackState::Unstacked
                && member.immich_visibility == remote.immich_visibility
                && member.fingerprints_complete()
                && member.originals().count() == 1
                && member
                    .originals()
                    .any(|x| x.role == ResourceRole::RawImage && x.bytes == raw.bytes)
                && tx.can_operate(&member.key, true)?
                && tx.visible_id(&member.key, true)?.is_some()
                && tx.fences(std::slice::from_ref(&member.key))?.is_empty()
                && tx
                    .journal::<crate::immich::PendingUpload>(&serde_json::to_string(&member.key)?)?
                    .is_some_and(|p| {
                        p.value.key == member.key
                            && p.value.source.key == a.key
                            && p.value.source.revision == a.revision
                            && p.value.resource == *raw
                            && p.value.live_id.is_none()
                    }) =>
        {
            Some(member.key.clone())
        }
        _ => return Ok(None),
    };
    Ok(Some(RawGap {
        resume_raw,
        source: a.key.clone(),
        jpeg: remote.key.clone(),
        name: raw.name.clone(),
        bytes,
    }))
}

pub(crate) fn held(tx: &ReadTx<'_>, a: &StoredAsset, target: &Target) -> Result<bool> {
    Ok(crate::workflow::raw_savings::held(tx, &a.key, target)?
        || tx
            .receipts_touching(std::slice::from_ref(&a.key))?
            .iter()
            .any(|r| {
                matches!(
                    r.phase,
                    TransferPhase::DeletingSource | TransferPhase::DeletionUncertain
                ) || (r.destination_provider == target.provider
                    && r.destination_scope == target.scope
                    && (r.phase == TransferPhase::Copying
                        || r.source
                            .iter()
                            .any(|x| x.key == a.key && x.revision == a.revision)))
            }))
}

impl RawGapSearch {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<RawGapPage> {
        let apple = tx
            .kv::<String>("apple.scope")?
            .ok_or(StoreError::Invalid)?
            .value;
        if self.after < 0
            || self.search.len() > 512
            || !full(s, &apple, &self.destination)
            || self.destination.provider != Provider::Immich
        {
            return Err(StoreError::Invalid);
        }
        let page = tx.apple_copy_page(&apple, self.after, true, &self.search)?;
        let mut gaps = Vec::new();
        let more = if page.len() == 128 {
            page.last().map(|r| r.0)
        } else {
            None
        };
        for (_, key) in page {
            if let Some(a) = tx.asset(&key)?
                && let Some(row) = manual_gap(tx, &a, &self.destination)?
            {
                gaps.push(row);
            }
        }
        Ok(RawGapPage { gaps, more })
    }
}

/// Avoid exporting a full library again just to rediscover complete copies.
/// Even ambiguous matches block unattended creation. They confer no receipts.
pub(crate) fn overlaps(tx: &ReadTx<'_>, a: &StoredAsset, target: &Target) -> Result<bool> {
    for file in a.originals() {
        if let Some(hash) = &file.sha1
            && !tx
                .original_matches(target.provider, &target.scope, hash)?
                .is_empty()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Rule {
    pub(crate) fn step(&self, tx: &ReadTx<'_>) -> Result<(i64, Option<AssetKey>)> {
        let boundary = if self.mode == CopyMode::RawThenNew {
            Some(self.raw_through.ok_or(StoreError::Invalid)?)
        } else {
            None
        };
        let raw = self.mode == CopyMode::RawGaps || boundary.is_some();
        let mut after = self.after;
        let page = tx.apple_copy_page(&self.apple, self.after, raw, "")?;
        let short = page.len() < 128;
        for (pk, k) in page {
            if let Some(end) = boundary
                && pk > end
            {
                return Ok((end, None));
            }
            after = pk;
            let Some(a) = tx.asset(&k)? else { continue };
            if !source_ok(tx, &a)? || held(tx, &a, &self.target)? {
                continue;
            }
            if (raw || (a.fingerprints_complete() && overlaps(tx, &a, &self.target)?))
                && gap(tx, &a, &self.target)?.is_none()
            {
                continue;
            }
            return Ok((pk, Some(k)));
        }
        if short {
            after = match boundary {
                Some(end) => end,
                None => after.max(tx.latest_apple_pk(&self.apple)?),
            };
        }
        Ok((after, None))
    }
    fn status(&self, tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<CopyStatus> {
        let available = full(s, &self.apple, &self.target);
        let (after, next) = if available && !self.paused && !s.busy {
            self.step(tx)?
        } else {
            (self.after, None)
        };
        Ok(CopyStatus {
            destination: self.target.clone(),
            mode: self.mode,
            copied: self.copied,
            skipped: self.skipped,
            paused: self.paused,
            available,
            next,
            advance: after > self.after,
        })
    }
}
pub(super) fn statuses(
    tx: &ReadTx<'_>,
    s: &SessionSnapshot,
    apple: &str,
) -> Result<Vec<CopyStatus>> {
    rules(tx)?
        .iter()
        .filter(|r| r.apple == apple)
        .map(|r| r.status(tx, s))
        .collect()
}
