use crate::{
    AssetPk, ReadTx, Result, ScopeId, StoreError, WriteTx, assets,
    model::{AssetKey, ImmichStackState, Provider, ResourceRole, StoredAsset, hex, normalize_sha1},
};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FenceKind {
    AppProtected,
    LiveHeld,
    MetadataIntentHold,
    AppleVisibility,
    ImmichVisibility,
    TrashPending,
    UncertainSource,
    DeletingSource,
    // A verified in-flight edit needs ordinary readback but excludes other writers.
    MetadataInFlight,
}
impl FenceKind {
    fn effects(self) -> (i64, i64, i64) {
        match self {
            Self::AppProtected | Self::LiveHeld => (1, 0, 1),
            Self::MetadataIntentHold | Self::AppleVisibility | Self::ImmichVisibility => (0, 1, 1),
            Self::TrashPending
            | Self::UncertainSource
            | Self::DeletingSource
            | Self::MetadataInFlight => (0, 0, 1),
        }
    }
}
const KINDS: [FenceKind; 9] = [
    FenceKind::AppProtected,
    FenceKind::LiveHeld,
    FenceKind::MetadataIntentHold,
    FenceKind::AppleVisibility,
    FenceKind::ImmichVisibility,
    FenceKind::TrashPending,
    FenceKind::UncertainSource,
    FenceKind::DeletingSource,
    FenceKind::MetadataInFlight,
];
#[derive(Debug)]
pub struct Fence {
    pub kind: FenceKind,
    pub key: AssetKey,
    pub witness: Option<String>,
    pub session: bool,
}
impl Fence {
    #[must_use]
    pub fn new(kind: FenceKind, key: &AssetKey) -> Self {
        Self {
            kind,
            key: key.clone(),
            witness: None,
            session: matches!(
                kind,
                FenceKind::MetadataIntentHold | FenceKind::MetadataInFlight
            ),
        }
    }
}
fn witness(asset: &StoredAsset) -> Option<String> {
    use ResourceRole::{Image, LiveVideo, RawImage, Video};
    let key = &asset.key;
    let mut originals = asset.originals();
    let first = originals.next()?;
    let bytes = if let Some(second) = originals.next() {
        if asset.resources.len() != 2
            || asset.is_offline
            || asset.immich_stack != ImmichStackState::Unstacked
        {
            return None;
        }
        let (parent, motion) = match (first.role, second.role) {
            (Image | RawImage, LiveVideo) => (first, second),
            (LiveVideo, Image | RawImage) => (second, first),
            _ => return None,
        };
        if parent.id != key.asset_id
            || motion.id == parent.id
            || parent.name == motion.name
            || motion.id.split('-').map(str::len).ne([8, 4, 4, 4, 12])
            || !motion
                .id
                .bytes()
                .all(|b| b == b'-' || b.is_ascii_hexdigit())
        {
            return None;
        }
        serde_json::to_vec(&(
            key,
            "IMAGE",
            normalize_sha1(parent.sha1.as_deref())?,
            "selectedLiveParent/v1",
            &motion.id,
            "unstacked",
        ))
        .ok()?
    } else {
        let (media, link) = match first.role {
            Image | RawImage => ("IMAGE", "unlinked"),
            Video => ("VIDEO", "forwardNull"),
            _ => return None,
        };
        serde_json::to_vec(&(
            key,
            media,
            normalize_sha1(first.sha1.as_deref())?,
            link,
            "unstacked",
        ))
        .ok()?
    };
    Some(hex(&Sha256::digest(bytes)))
}
impl ReadTx<'_> {
    pub fn metadata_held(&self, k: &AssetKey, operation: Option<&str>) -> Result<bool> {
        let owner =
            operation.map(|id| format!("j{}:{id}", crate::journal::JournalFamily::Metadata as i64));
        Ok(self.db.prepare_cached("SELECT EXISTS(SELECT 1 FROM fence WHERE provider=? AND scope=? AND native_id=? AND kind IN (?,?) AND owner IS NOT ?)")?.query_row(params![k.provider as i64,k.scope,k.asset_id,FenceKind::MetadataIntentHold as i64,FenceKind::MetadataInFlight as i64,owner],|row|row.get(0))?)
    }
    pub fn session_held(&self, kind: FenceKind, k: &AssetKey) -> Result<bool> {
        Ok(self.db.prepare_cached("SELECT EXISTS(SELECT 1 FROM fence WHERE provider=? AND scope=? AND native_id=? AND kind=? AND session=1)")?.query_row(params![k.provider as i64,k.scope,k.asset_id,kind as i64],|row|row.get(0))?)
    }
    pub fn has_session_fences(&self, kind: FenceKind) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM fence WHERE session=1 AND kind=?)",
            [kind as i64],
            |r| r.get(0),
        )?)
    }
    pub fn session_keys(&self, kind: FenceKind) -> Result<BTreeSet<AssetKey>> {
        self.db
            .prepare_cached(
                "SELECT provider,scope,native_id FROM fence WHERE session=1 AND kind=?",
            )?
            .query_map([kind as i64], |r| {
                Ok(AssetKey {
                    provider: assets::provider(r.get(0)?)?,
                    scope: r.get(1)?,
                    asset_id: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()
            .map_err(Into::into)
    }
    pub fn fences(&self, keys: &[AssetKey]) -> Result<Vec<(AssetKey, FenceKind)>> {
        let mut hits = vec![];
        let mut stmt = self.db.prepare_cached(
            "SELECT kind FROM fence
             WHERE provider=? AND scope=? AND native_id=? AND satisfied=0",
        )?;
        for k in keys {
            for code in stmt.query_map(params![k.provider as i64, k.scope, k.asset_id], |r| {
                r.get::<_, u8>(0)
            })? {
                hits.push((
                    k.clone(),
                    *KINDS.get(usize::from(code?)).ok_or(StoreError::Invalid)?,
                ));
            }
        }
        Ok(hits)
    }
    pub fn can_operate(&self, k: &AssetKey, apple_ok: bool) -> Result<bool> {
        self.allowed(k, apple_ok, false)
    }
    pub fn can_present(&self, k: &AssetKey, apple_ok: bool) -> Result<bool> {
        self.allowed(k, apple_ok, true)
    }
    fn allowed(&self, k: &AssetKey, apple_ok: bool, present: bool) -> Result<bool> {
        let Some(pk) = assets::lookup(self.db, k)? else {
            return Ok(false);
        };
        Ok(self
            .db
            .prepare_cached(
                "SELECT eligible AND (?2 OR (operate_blocks=0 AND duplicate_in_scan=0)) AND
             (?3 OR EXISTS(SELECT 1 FROM scan_seen
             WHERE scope_id=asset.scope_id AND asset_pk=asset.pk)) FROM asset
             WHERE pk=?1",
            )?
            .query_row(
                params![pk, present, apple_ok || k.provider != Provider::Apple],
                |r| r.get(0),
            )?)
    }
}
impl WriteTx<'_> {
    pub fn session_key(&mut self, kind: FenceKind, key: &AssetKey, held: bool) -> Result<()> {
        let owner = format!("s{}:session", kind as i64);
        if held {
            self.db.execute(
                "INSERT OR IGNORE INTO fence VALUES(?,?,?,?,?,1,NULL,0)",
                params![
                    key.provider as i64,
                    key.scope,
                    key.asset_id,
                    kind as i64,
                    owner
                ],
            )?;
        } else {
            self.db.execute("DELETE FROM fence WHERE provider=? AND scope=? AND native_id=? AND kind=? AND owner=?",params![key.provider as i64,key.scope,key.asset_id,kind as i64,owner])?;
        }
        self.recount_key(key)
    }
    pub fn set_fences(&mut self, owner: &str, kind: FenceKind, keys: &[AssetKey]) -> Result<()> {
        let fences = keys
            .iter()
            .map(|key| {
                let mut f = Fence::new(kind, key);
                f.session = true;
                f
            })
            .collect::<Vec<_>>();
        self.replace_fences(&format!("s{}:{owner}", kind as i64), &fences)
    }
    pub fn clear_fences(&mut self, owner: &str, kind: FenceKind) -> Result<()> {
        self.set_fences(owner, kind, &[])
    }
    pub(crate) fn replace_fences(&mut self, owner: &str, fences: &[Fence]) -> Result<()> {
        let mut changed = self
            .db
            .prepare_cached("DELETE FROM fence WHERE owner=? RETURNING provider,scope,native_id")?
            .query_map([owner], |r| {
                Ok(AssetKey {
                    provider: assets::provider(r.get(0)?)?,
                    scope: r.get(1)?,
                    asset_id: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<BTreeSet<_>>>()?;
        for f in fences {
            let k = &f.key;
            self.db
                .prepare_cached("INSERT INTO fence VALUES(?,?,?,?,?,?,?,0)")?
                .execute(params![
                    k.provider as i64,
                    k.scope,
                    k.asset_id,
                    f.kind as i64,
                    owner,
                    f.session,
                    f.witness.as_deref().map(str::as_bytes)
                ])?;
            changed.insert(k.clone());
        }
        for key in changed {
            self.recount_key(&key)?;
        }
        Ok(())
    }
    pub(crate) fn recount_key(&mut self, key: &AssetKey) -> Result<()> {
        if let Some(pk) = assets::lookup(self.db, key)? {
            self.touch_old(pk)?;
            self.recount(pk, &assets::load(self.db, pk)?)?;
        }
        Ok(())
    }
    pub(crate) fn recount(&mut self, pk: i64, a: &StoredAsset) -> Result<()> {
        let k = &a.key;
        let rows = self
            .db
            .prepare_cached(
                "SELECT kind, witness FROM fence
             WHERE provider=? AND scope=? AND native_id=?",
            )?
            .query_map(params![k.provider as i64, k.scope, k.asset_id], |r| {
                Ok((r.get::<_, u8>(0)?, r.get::<_, Option<Vec<u8>>>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let conditional = FenceKind::ImmichVisibility as u8;
        let mut satisfied = false;
        if rows.iter().any(|(kind, _)| *kind == conditional) {
            let full: bool = self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM full_access
             WHERE scope_id=(SELECT scope_id FROM asset WHERE pk=?))",
                [pk],
                |r| r.get(0),
            )?;
            let current = witness(a);
            satisfied = full
                && current.is_some()
                && rows
                    .iter()
                    .filter(|(kind, _)| *kind == conditional)
                    .all(|(_, w)| {
                        let Some((mode, digest)) = w.as_deref().and_then(<[u8]>::split_first)
                        else {
                            return false;
                        };
                        (*mode == b'A'
                            || !a
                                .resources
                                .iter()
                                .any(|r| r.role == ResourceRole::LiveVideo))
                            && Some(digest) == current.as_deref().map(str::as_bytes)
                    });
            self.db.execute(
                "UPDATE fence SET satisfied=?
             WHERE provider=? AND scope=? AND native_id=? AND kind=?",
                params![
                    satisfied,
                    k.provider as i64,
                    k.scope,
                    k.asset_id,
                    conditional
                ],
            )?;
        }
        let hidden = i64::from(!a.content_visible());
        let (mut hard, mut soft, mut operate) = (0, hidden, hidden);
        for (code, _) in rows {
            if code == conditional && satisfied {
                continue;
            }
            let (hard_delta, soft_delta, operate_delta) = KINDS
                .get(usize::from(code))
                .ok_or(StoreError::Invalid)?
                .effects();
            hard += hard_delta;
            soft += soft_delta;
            operate += operate_delta;
        }
        self.db
            .prepare_cached(
                "UPDATE asset SET hard_blocks=?, soft_blocks=?, operate_blocks=?
             WHERE pk=? AND (hard_blocks, soft_blocks, operate_blocks)<>(?1, ?2, ?3)",
            )?
            .execute(params![hard, soft, operate, pk])?;
        self.refresh_eligibility(pk)?;
        self.project(pk, k)
    }
    pub fn set_full_access(&mut self, scope: ScopeId, full: bool) -> Result<()> {
        // An unchanged PhotoKit token grants access without finishing a scan.
        if full {
            self.restore_past(scope.0)?;
        }
        let changed = self.db.execute(
            if full {
                "INSERT OR IGNORE INTO full_access VALUES(?)"
            } else {
                "DELETE FROM full_access WHERE scope_id=?"
            },
            [scope.0],
        )?;
        if changed == 0 {
            return Ok(());
        }
        let name = self
            .db
            .query_row(
                "SELECT name FROM scope WHERE provider=1 AND id=?",
                [scope.0],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        if let Some(scope) = name {
            let ids = self
                .db
                .prepare(
                    "SELECT DISTINCT native_id FROM fence INDEXED BY fence_owner
             WHERE kind=? AND provider=1 AND scope=?",
                )?
                .query_map(params![FenceKind::ImmichVisibility as i64, scope], |r| {
                    r.get::<_, String>(0)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for asset_id in ids {
                self.recount_key(&AssetKey {
                    provider: Provider::Immich,
                    scope: scope.clone(),
                    asset_id,
                })?;
            }
        }
        Ok(())
    }
    pub fn grant_live_parent(&mut self, key: &AssetKey) -> Result<()> {
        let holds = self.read().fences(std::slice::from_ref(key))?;
        if key.provider != Provider::Immich
            || holds.is_empty()
            || holds.iter().any(|(_, kind)| *kind != FenceKind::LiveHeld)
            || self.read().session_held(FenceKind::LiveHeld, key)?
        {
            return Err(StoreError::Invalid);
        }
        let pk = AssetPk(assets::lookup(self.db, key)?.ok_or(StoreError::Invalid)?);
        self.grant_presentation(pk, true)?;
        self.db.execute(
            "UPDATE asset SET eligible=1 WHERE pk=? AND NOT duplicate_in_scan AND hard_blocks=? AND operate_blocks=hard_blocks",
            params![pk.0, i64::try_from(holds.len()).map_err(|_| StoreError::Invalid)?],
        )?;
        self.prefer_preview(pk)
    }
    pub fn grant_key_presentation(&mut self, key: &AssetKey, grant: bool) -> Result<()> {
        if let Some(pk) = crate::assets::lookup(self.db, key)? {
            self.grant_presentation(AssetPk(pk), grant)?;
        }
        Ok(())
    }
    pub fn grant_presentation(&mut self, pk: AssetPk, grant: bool) -> Result<()> {
        self.touch_old(pk.0)?;
        self.db.execute(
            if grant {
                "INSERT OR IGNORE INTO presentation_grant VALUES(?)"
            } else {
                "DELETE FROM presentation_grant WHERE asset_pk=?"
            },
            [pk.0],
        )?;
        self.refresh_eligibility(pk.0)
    }
    pub fn prefer_preview(&mut self, pk: AssetPk) -> Result<()> {
        self.touch_old(pk.0)?;
        self.db.execute(
            "DELETE FROM preview_preference WHERE asset_pk=?1 OR asset_pk IN (SELECT pk
             FROM asset WHERE photo_id=(SELECT photo_id FROM asset
             WHERE pk=?1))",
            [pk.0],
        )?;
        if self.db.execute(
            "INSERT INTO preview_preference SELECT pk FROM asset
             WHERE eligible AND pk=?",
            [pk.0],
        )? != 1
        {
            return Err(StoreError::Invalid);
        }
        Ok(())
    }
}
