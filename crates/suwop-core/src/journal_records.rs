use crate::{
    amazon::{UploadRecord, UploadRecordPhase},
    app::SavedLibrary,
    apple_visibility::{AppleVisibilityOperation, VisibilityOutcome},
    editing::PendingEditPaste,
    external_import::{ImportJournal, ImportPhase},
    immich::{PendingUpload, UploadIntent, UploadPhase},
    immich_live_writes::{
        self as live, Batch, LegacyReconciliation, Outcome, StepRef, UnstartedClosure,
    },
    immich_visibility::{
        ImmichVisibility, ImmichVisibilityOperation, ImmichVisibilityOperationKind,
    },
    metadata::{MetadataOutcome, MetadataRecord},
    protection::PersistentProtectedEntry,
    trash::{AppleTrashOperation, AppleTrashOutcome, TrashOperation},
};
use std::{borrow::Cow, collections::BTreeSet};
use suwop_catalog::{
    ReadTx, StoreError,
    fences::{Fence, FenceKind},
    journal::{JournalFamily, JournalRecord, RefKind},
    settings::{ConnectionRow, Roster},
};
type Result<T> = std::result::Result<T, StoreError>;
fn valid<T>(r: std::result::Result<T, String>) -> Result<T> {
    r.map_err(|_| StoreError::Invalid)
}
fn require(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(StoreError::Invalid) }
}
macro_rules! record {
    ($family:ident,format_version) => {
        const FAMILY: JournalFamily = JournalFamily::$family;
        fn id(&self) -> Cow<'_, str> {
            Cow::Borrowed(&self.id)
        }
        fn phase(&self) -> i64 {
            i64::from(self.format_version)
        }
    };
    ($family:ident,$field:ident) => {
        const FAMILY: JournalFamily = JournalFamily::$family;
        fn id(&self) -> Cow<'_, str> {
            Cow::Borrowed(&self.id)
        }
        fn phase(&self) -> i64 {
            self.$field as i64
        }
    };
}
macro_rules! named {
    () => {
        fn names(&self) -> Vec<String> {
            vec![self.id.clone()]
        }
    };
}
impl JournalRecord for ImportJournal {
    record!(Import, phase);
    named!();
    fn validate(&self, prior: Option<&Self>, _: &ReadTx<'_>) -> Result<()> {
        valid(crate::external_import::validate_transition(
            prior.map_or(&[], std::slice::from_ref),
            std::slice::from_ref(self),
        ))
    }
    fn starts_attempt(&self, prior: Option<&Self>) -> bool {
        self.phase == ImportPhase::Submitting
            && prior.is_some_and(|p| p.phase == ImportPhase::Prepared)
    }
    fn recovery(&self) -> Result<Option<Self>> {
        match self.phase {
            ImportPhase::Prepared => valid(self.cancel_before_submission()).map(Some),
            ImportPhase::Submitting => Ok(Some(self.recover())),
            _ => Ok(None),
        }
    }
}
impl JournalRecord for MetadataRecord {
    record!(Metadata, outcome);
    named!();
    fn validate(&self, prior: Option<&Self>, tx: &ReadTx<'_>) -> Result<()> {
        if let Some(id) = &self.restores {
            require(tx.journal::<Self>(id)?.is_some())?;
        }
        valid(crate::metadata::validate_record_transition(
            prior.map_or(&[], std::slice::from_ref),
            std::slice::from_ref(self),
        ))
    }
    fn refs(&self) -> Vec<(RefKind, String)> {
        self.restores
            .iter()
            .map(|id| (RefKind::Restore, id.clone()))
            .collect()
    }
    fn fences(&self) -> Vec<Fence> {
        if self.outcome == MetadataOutcome::SubmittedUnknown {
            self.keys
                .iter()
                .map(|k| Fence::new(FenceKind::MetadataIntentHold, k))
                .collect()
        } else {
            vec![]
        }
    }
}
fn apple_scope(tx: &ReadTx<'_>) -> Result<String> {
    Ok(tx
        .kv::<String>("apple.scope")?
        .ok_or(StoreError::Invalid)?
        .value)
}
impl JournalRecord for AppleVisibilityOperation {
    record!(AppleVisibility, outcome);
    named!();
    fn starts_attempt(&self, p: Option<&Self>) -> bool {
        p.is_none() && self.outcome == VisibilityOutcome::Unknown
    }
    fn validate(&self, _: Option<&Self>, tx: &ReadTx<'_>) -> Result<()> {
        valid(crate::apple_visibility::validate_operation(
            self,
            &apple_scope(tx)?,
        ))
    }
    fn fences(&self) -> Vec<Fence> {
        self.targets
            .iter()
            .filter(|t| self.fences(&t.key))
            .map(|t| Fence::new(FenceKind::AppleVisibility, &t.key))
            .collect()
    }
}
impl JournalRecord for ImmichVisibilityOperation {
    record!(ImmichVisibility, outcome);
    named!();
    fn starts_attempt(&self, p: Option<&Self>) -> bool {
        p.is_none() && self.outcome == VisibilityOutcome::Unknown
    }
    fn validate(&self, p: Option<&Self>, tx: &ReadTx<'_>) -> Result<()> {
        valid(crate::immich_visibility::validate_operation(self))?;
        if let Some(old) = p
            && tx.referenced(RefKind::Legacy, &self.id)?
        {
            let mut expected = old.clone();
            expected.observation = self.observation;
            expected.album_membership_observation = self.album_membership_observation;
            expected
                .selected_observation
                .clone_from(&self.selected_observation);
            require(serde_json::to_value(expected)? == serde_json::to_value(self)?)?;
        }
        Ok(())
    }
    fn fences(&self) -> Vec<Fence> {
        if self.selected_observation.is_none()
            && self.observation.is_none()
            && self.outcome == VisibilityOutcome::NotApplied
        {
            return vec![];
        }
        let mut f = Fence::new(FenceKind::ImmichVisibility, &self.key);
        if self.selected_observation.is_none()
            && self
                .observation
                .is_some_and(|v| v != ImmichVisibility::Locked)
        {
            let tag = if self.kind == ImmichVisibilityOperationKind::OrdinaryArchive {
                'A'
            } else {
                'L'
            };
            f.witness = Some(format!("{tag}{}", self.witness_digest));
        }
        vec![f]
    }
}
fn refs(steps: &[StepRef]) -> Vec<(RefKind, String)> {
    let mut retired = BTreeSet::new();
    let mut rows = vec![];
    for s in steps {
        rows.push((RefKind::Discharge, s.step_id.clone()));
        if retired.insert(&s.batch_id) {
            rows.push((RefKind::Retire, s.batch_id.clone()));
        }
    }
    rows
}
fn targets(tx: &ReadTx<'_>, steps: &[StepRef]) -> Result<SavedLibrary> {
    let mut state = SavedLibrary::default();
    for id in steps.iter().map(|s| &s.batch_id).collect::<BTreeSet<_>>() {
        state
            .immich_live_operations
            .push(tx.journal::<Batch>(id)?.ok_or(StoreError::Invalid)?.value);
    }
    Ok(state)
}
fn batch_names(batch: &Batch) -> Result<BTreeSet<String>> {
    let mut ids = BTreeSet::new();
    valid(live::validate::batch_structure(batch, &mut ids))?;
    valid(live::validate::outcomes(batch, &mut ids))?;
    Ok(ids)
}
impl JournalRecord for Batch {
    const FAMILY: JournalFamily = JournalFamily::Live;
    fn id(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.id)
    }
    fn phase(&self) -> i64 {
        match self
            .steps
            .iter()
            .find(|s| !matches!(s.outcome, Outcome::Applied { .. }))
            .map(|s| &s.outcome)
        {
            Some(Outcome::Unknown { accepted: None, .. }) => 0,
            Some(Outcome::Unknown { .. }) => 1,
            Some(Outcome::NotStarted) => 2,
            Some(Outcome::NotApplied { .. }) => 3,
            _ => 4,
        }
    }
    fn changes_outcome(&self, p: &Self) -> bool {
        self.steps != p.steps
    }
    fn starts_attempt(&self, p: Option<&Self>) -> bool {
        self.phase() == 0 && p.is_none_or(|old| old.phase() == 2)
    }
    fn names(&self) -> Vec<String> {
        batch_names(self).unwrap_or_default().into_iter().collect()
    }
    fn refs(&self) -> Vec<(RefKind, String)> {
        refs(&self.intent.supersedes)
    }
    fn fences(&self) -> Vec<Fence> {
        self.intent
            .resources
            .iter()
            .map(|r| Fence::new(FenceKind::LiveHeld, &r.initial.key))
            .collect()
    }
    fn validate(&self, prior: Option<&Self>, tx: &ReadTx<'_>) -> Result<()> {
        let mut names = batch_names(self)?;
        if let Some(p) = prior {
            if valid(live::transitions::changed_outcome(p, self))? {
                require(!tx.referenced(RefKind::Retire, &self.id)?)?;
            }
        } else {
            valid(live::transitions::initial_intent(self))?;
        }
        let state = SavedLibrary {
            immich_live_operations: vec![self.clone()],
            ..SavedLibrary::default()
        };
        valid(live::references::validate_records(
            &state,
            &targets(tx, &self.intent.supersedes)?,
            &mut names,
        ))
    }
}
impl JournalRecord for UnstartedClosure {
    record!(Closure, format_version);
    named!();
    fn starts_attempt(&self, _: Option<&Self>) -> bool {
        false
    }
    fn refs(&self) -> Vec<(RefKind, String)> {
        refs(&self.references)
    }
    fn validate(&self, _: Option<&Self>, tx: &ReadTx<'_>) -> Result<()> {
        let state = SavedLibrary {
            immich_live_unstarted_closures: vec![self.clone()],
            ..SavedLibrary::default()
        };
        valid(live::references::validate_records(
            &state,
            &targets(tx, &self.references)?,
            &mut BTreeSet::new(),
        ))
    }
}
impl JournalRecord for LegacyReconciliation {
    record!(Reconciliation, format_version);
    named!();
    fn starts_attempt(&self, _: Option<&Self>) -> bool {
        false
    }
    fn refs(&self) -> Vec<(RefKind, String)> {
        self.legacy
            .iter()
            .map(|r| (RefKind::Legacy, r.operation_id.clone()))
            .collect()
    }
    fn validate(&self, _: Option<&Self>, tx: &ReadTx<'_>) -> Result<()> {
        let mut state = SavedLibrary {
            immich_live_legacy_reconciliations: vec![self.clone()],
            ..SavedLibrary::default()
        };
        for r in &self.legacy {
            state.immich_visibility_operations.push(
                tx.journal::<ImmichVisibilityOperation>(&r.operation_id)?
                    .ok_or(StoreError::Invalid)?
                    .value,
            );
        }
        valid(live::references::validate_records(
            &state,
            &state,
            &mut BTreeSet::new(),
        ))
    }
}
fn identity(data: &impl serde::Serialize) -> Cow<'static, str> {
    Cow::Owned(serde_json::to_string(data).unwrap_or_default())
}
impl JournalRecord for UploadRecord {
    const FAMILY: JournalFamily = JournalFamily::Amazon;
    fn id(&self) -> Cow<'_, str> {
        identity(&(
            &self.scope,
            &self.receipt_id,
            &self.name,
            &self.signature,
            &self.md5,
        ))
    }
    fn phase(&self) -> i64 {
        self.phase() as i64
    }
    fn validate(&self, p: Option<&Self>, _: &ReadTx<'_>) -> Result<()> {
        use UploadRecordPhase::{Created, Submitting, Verified};
        require(match (p.map(Self::phase), self.phase()) {
            (None, Submitting) | (Some(Submitting), Created) => true,
            (Some(Created), Verified) => p.is_some_and(|v| v.node_id == self.node_id),
            _ => false,
        })
    }
}
impl JournalRecord for UploadIntent {
    const FAMILY: JournalFamily = JournalFamily::UploadIntent;
    fn id(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.token)
    }
    fn phase(&self) -> i64 {
        0
    }
    fn validate(&self, p: Option<&Self>, _: &ReadTx<'_>) -> Result<()> {
        require(p.is_none())
    }
}
impl suwop_catalog::journal::Promotion<UploadIntent> for PendingUpload {
    fn matches_intent(&self, intent: &UploadIntent) -> bool {
        self.key.provider == crate::domain::Provider::Immich
            && self.key.scope == intent.scope
            && self.source == intent.source
            && self.resource == intent.resource
            && self.signature == intent.signature
            && self.live_id == intent.live_id
    }
}
impl JournalRecord for PendingUpload {
    const FAMILY: JournalFamily = JournalFamily::PendingUpload;
    fn id(&self) -> Cow<'_, str> {
        identity(&self.key)
    }
    fn phase(&self) -> i64 {
        self.phase as i64
    }
    fn starts_attempt(&self, p: Option<&Self>) -> bool {
        p.is_some_and(|old| old.phase == UploadPhase::MetadataPending)
            && self.phase == UploadPhase::MetadataStarted
    }
    fn validate(&self, p: Option<&Self>, _: &ReadTx<'_>) -> Result<()> {
        if let Some(old) = p {
            let mut expected = old.clone();
            expected.phase = UploadPhase::MetadataStarted;
            require(
                self.starts_attempt(p)
                    && serde_json::to_value(expected)? == serde_json::to_value(self)?,
            )
        } else {
            require(self.phase == UploadPhase::MetadataPending)
        }
    }
}
impl JournalRecord for PendingEditPaste {
    const FAMILY: JournalFamily = JournalFamily::EditPaste;
    fn id(&self) -> Cow<'_, str> {
        identity(&self.key)
    }
    fn phase(&self) -> i64 {
        0
    }
}
impl JournalRecord for PersistentProtectedEntry {
    const FAMILY: JournalFamily = JournalFamily::Protection;
    fn id(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.id)
    }
    fn phase(&self) -> i64 {
        0
    }
    fn fences(&self) -> Vec<Fence> {
        vec![Fence::new(FenceKind::AppProtected, &self.key)]
    }
}
impl JournalRecord for TrashOperation {
    record!(Trash, action);
    fn fences(&self) -> Vec<Fence> {
        self.assets
            .iter()
            .map(|a| {
                let mut fence = Fence::new(FenceKind::TrashPending, &a.key);
                fence.witness = Some(a.checksum.clone());
                fence
            })
            .collect()
    }
}
impl JournalRecord for AppleTrashOperation {
    record!(AppleTrash, outcome);
    fn starts_attempt(&self, p: Option<&Self>) -> bool {
        p.is_none() && self.outcome == AppleTrashOutcome::Unknown
    }
    fn validate(&self, _: Option<&Self>, tx: &ReadTx<'_>) -> Result<()> {
        valid(crate::trash::validate_apple_trash_operation(
            self,
            &apple_scope(tx)?,
        ))
    }
    fn fences(&self) -> Vec<Fence> {
        self.assets
            .iter()
            .map(|a| {
                let mut fence = Fence::new(FenceKind::TrashPending, &a.key);
                fence.witness = Some(a.checksums().into_iter().collect::<Vec<_>>().join(","));
                fence
            })
            .collect()
    }
}
impl Roster for SavedLibrary {
    fn validate(&self) -> Result<()> {
        valid(crate::connections::validate(self))
    }
    fn rows(&self) -> Result<Vec<ConnectionRow>> {
        let mut rows = Vec::new();
        for c in &self.immich_connections {
            rows.push(ConnectionRow {
                kind: 0,
                id: c.scope.clone(),
                body: serde_json::to_string(c)?,
            });
        }
        for c in &self.amazon_connections {
            rows.push(ConnectionRow {
                kind: 1,
                id: c.scope.clone(),
                body: serde_json::to_string(c)?,
            });
        }
        for c in &self.connection_names {
            rows.push(ConnectionRow {
                kind: 2,
                id: serde_json::to_string(&c.key)?,
                body: serde_json::to_string(c)?,
            });
        }
        if let Some(c) = &self.connection {
            rows.push(ConnectionRow {
                kind: 3,
                id: String::new(),
                body: serde_json::to_string(c)?,
            });
        }
        if let Some(c) = &self.amazon_connection {
            rows.push(ConnectionRow {
                kind: 4,
                id: String::new(),
                body: serde_json::to_string(c)?,
            });
        }
        Ok(rows)
    }
    fn from_rows(rows: Vec<ConnectionRow>) -> Result<Self> {
        let mut state = Self::default();
        for r in rows {
            match r.kind {
                0 => state
                    .immich_connections
                    .push(serde_json::from_str(&r.body)?),
                1 => state
                    .amazon_connections
                    .push(serde_json::from_str(&r.body)?),
                2 => state.connection_names.push(serde_json::from_str(&r.body)?),
                3 => state.connection = Some(serde_json::from_str(&r.body)?),
                4 => state.amazon_connection = Some(serde_json::from_str(&r.body)?),
                _ => return Err(StoreError::Invalid),
            }
        }
        Ok(state)
    }
}

#[cfg(feature = "test-support")]
#[must_use]
pub fn content_access(
    library: &SavedLibrary,
    grants: &BTreeSet<crate::domain::AssetKey>,
) -> Vec<(crate::domain::AssetKey, bool, bool)> {
    let access = crate::privacy::ContentAccess::new(library);
    library
        .snapshots
        .iter()
        .flat_map(|s| &s.assets)
        .map(|a| {
            (
                a.key.clone(),
                access.can_operate(&a.key),
                access.can_present(&a.key, grants),
            )
        })
        .collect()
}
