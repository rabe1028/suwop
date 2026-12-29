#[cfg(feature = "test-support")]
use crate::app::CatalogFixture;
use crate::{
    amazon::{UploadRecord, UploadRecordPhase},
    apple_visibility::{AppleVisibilityOperation, VisibilityOutcome},
    editing::PendingEditPaste,
    external_import::{ImportJournal, ImportPhase},
    immich::{PendingUpload, UploadIntent, UploadPhase},
    immich_live_writes::{self as live, Batch, Outcome, StepRef, UnstartedClosure},
    immich_visibility::{
        ImmichVisibility, ImmichVisibilityOperation, ImmichVisibilityOperationKind,
    },
    metadata::{MetadataOutcome, MetadataRecord},
    protection::PersistentProtectedEntry,
    trash::{AppleTrashOperation, AppleTrashOutcome, TrashOperation},
};
use std::{borrow::Cow, collections::BTreeSet};
use suwop_domain::{
    journal::{InvalidRecord, JournalFacts, JournalFamily, JournalRecord, Promotion, RefKind},
    protection::{Fence, FenceKind},
};
use suwop_repository::{
    StoreError,
    settings::{ConnectionRow, Roster},
};
fn valid<T>(r: Result<T, String>) -> Result<T, InvalidRecord> {
    r.map_err(|_| InvalidRecord)
}
fn require(ok: bool) -> Result<(), InvalidRecord> {
    if ok { Ok(()) } else { Err(InvalidRecord) }
}
fn stored_form(record: &impl serde::Serialize) -> Result<serde_json::Value, InvalidRecord> {
    serde_json::to_value(record).map_err(|_| InvalidRecord)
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
    fn validate<F: JournalFacts>(&self, prior: Option<&Self>, _: &F) -> Result<(), F::Error> {
        Ok(valid(crate::external_import::validate_transition(
            prior.map_or(&[], std::slice::from_ref),
            std::slice::from_ref(self),
        ))?)
    }
    fn starts_attempt(&self, prior: Option<&Self>) -> bool {
        self.phase == ImportPhase::Submitting
            && prior.is_some_and(|p| p.phase == ImportPhase::Prepared)
    }
    fn recovery(&self) -> Result<Option<Self>, InvalidRecord> {
        match self.phase {
            ImportPhase::Prepared => valid(self.cancel_before_submission()).map(Some),
            ImportPhase::Submitting => Ok(Some(self.recover())),
            _ => Ok(None),
        }
    }
}
impl JournalRecord for MetadataRecord {
    record!(Metadata, outcome);
    fn subjects(&self) -> Vec<&crate::domain::AssetKey> {
        self.keys.iter().collect()
    }
    named!();
    fn validate<F: JournalFacts>(&self, prior: Option<&Self>, facts: &F) -> Result<(), F::Error> {
        if let Some(id) = &self.restores {
            require(facts.record::<Self>(id)?.is_some())?;
        }
        Ok(valid(crate::metadata::validate_record_transition(
            prior.map_or(&[], std::slice::from_ref),
            std::slice::from_ref(self),
        ))?)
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
fn apple_scope<F: JournalFacts>(facts: &F) -> Result<String, F::Error> {
    facts.apple_library()?.ok_or_else(|| InvalidRecord.into())
}
impl JournalRecord for AppleVisibilityOperation {
    record!(AppleVisibility, outcome);
    fn subjects(&self) -> Vec<&crate::domain::AssetKey> {
        self.targets.iter().map(|t| &t.key).collect()
    }
    named!();
    fn starts_attempt(&self, p: Option<&Self>) -> bool {
        p.is_none() && self.outcome == VisibilityOutcome::Unknown
    }
    fn validate<F: JournalFacts>(&self, _: Option<&Self>, facts: &F) -> Result<(), F::Error> {
        Ok(valid(crate::apple_visibility::validate_operation(
            self,
            &apple_scope(facts)?,
        ))?)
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
    fn validate<F: JournalFacts>(&self, _: Option<&Self>, _: &F) -> Result<(), F::Error> {
        Ok(valid(crate::immich_visibility::validate_operation(self))?)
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
fn targets<F: JournalFacts>(facts: &F, steps: &[StepRef]) -> Result<live::LiveRows, F::Error> {
    let mut state = live::LiveRows::default();
    for id in steps.iter().map(|s| &s.batch_id).collect::<BTreeSet<_>>() {
        state
            .immich_live_operations
            .push(facts.record::<Batch>(id)?.ok_or(InvalidRecord)?);
    }
    Ok(state)
}
fn batch_names(batch: &Batch) -> Result<BTreeSet<String>, InvalidRecord> {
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
    fn validate<F: JournalFacts>(&self, prior: Option<&Self>, facts: &F) -> Result<(), F::Error> {
        let mut names = batch_names(self)?;
        if let Some(p) = prior {
            if valid(live::transitions::changed_outcome(p, self))? {
                require(!facts.retired(&self.id)?)?;
            }
        } else {
            valid(live::transitions::initial_intent(self))?;
        }
        let state = live::LiveRows {
            immich_live_operations: vec![self.clone()],
            ..live::LiveRows::default()
        };
        Ok(valid(live::references::validate_records(
            &state,
            &targets(facts, &self.intent.supersedes)?,
            &mut names,
        ))?)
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
    fn validate<F: JournalFacts>(&self, _: Option<&Self>, facts: &F) -> Result<(), F::Error> {
        let state = live::LiveRows {
            immich_live_unstarted_closures: vec![self.clone()],
            ..live::LiveRows::default()
        };
        Ok(valid(live::references::validate_records(
            &state,
            &targets(facts, &self.references)?,
            &mut BTreeSet::new(),
        ))?)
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
    fn validate<F: JournalFacts>(&self, p: Option<&Self>, _: &F) -> Result<(), F::Error> {
        use UploadRecordPhase::{Created, Submitting, Verified};
        Ok(require(match (p.map(Self::phase), self.phase()) {
            (None, Submitting) | (Some(Submitting), Created) => true,
            (Some(Created), Verified) => p.is_some_and(|v| v.node_id == self.node_id),
            _ => false,
        })?)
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
    fn validate<F: JournalFacts>(&self, p: Option<&Self>, _: &F) -> Result<(), F::Error> {
        Ok(require(p.is_none())?)
    }
}
impl Promotion<UploadIntent> for PendingUpload {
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
    fn validate<F: JournalFacts>(&self, p: Option<&Self>, _: &F) -> Result<(), F::Error> {
        if let Some(old) = p {
            let mut expected = old.clone();
            expected.phase = UploadPhase::MetadataStarted;
            Ok(require(
                self.starts_attempt(p) && stored_form(&expected)? == stored_form(self)?,
            )?)
        } else {
            Ok(require(self.phase == UploadPhase::MetadataPending)?)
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
    fn validate<F: JournalFacts>(&self, _: Option<&Self>, facts: &F) -> Result<(), F::Error> {
        Ok(valid(crate::trash::validate_apple_trash_operation(
            self,
            &apple_scope(facts)?,
        ))?)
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
use crate::workflow::roster::Roster as Accounts;
impl Roster for Accounts {
    fn validate(&self) -> Result<(), StoreError> {
        Ok(valid(crate::connections::validate_roster(self))?)
    }
    fn rows(&self) -> Result<Vec<ConnectionRow>, StoreError> {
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
    fn from_rows(rows: Vec<ConnectionRow>) -> Result<Self, StoreError> {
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
    library: &CatalogFixture,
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
