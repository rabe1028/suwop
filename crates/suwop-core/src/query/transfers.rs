use super::{
    AssetKey, Provider, ReadTx, Result, SessionSnapshot, StoreError, TransferIntent, TransferPhase,
    TransferReceipt, bounded, library,
};
pub use crate::transfer_presentation::TransferTarget;
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TransferTargets {}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Receipts {
    pub after: Option<ReceiptCursor>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReceiptCursor {
    pub created_at: f64,
    pub id: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReceiptSummary {
    pub id: String,
    pub created_at: f64,
    pub phase: TransferPhase,
    pub intent: TransferIntent,
    pub sources: u32,
    pub destinations: u32,
    pub names: Vec<String>,
    pub move_blockers: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReceiptDetail {
    pub id: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReceiptInfo {
    pub receipt: Option<TransferReceipt>,
    pub move_blockers: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalPage {
    pub family: HistoryFamily,
    pub after: Option<i64>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub ordinal: i64,
    pub record: HistoryRecord,
    pub photos_handoff: Option<bool>,
    pub visibility: Option<crate::apple_visibility::AppleVisibilitySummary>,
    pub restore: Option<crate::metadata::MetadataRestoreAvailability>,
}
impl TransferTargets {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<crate::transfer_presentation::TransferTarget>> {
        let library = library::roster(tx, s)?;
        let destinations = crate::browser::gallery_destinations(&library);
        Ok(crate::transfer_presentation::project(&library, &[], &destinations).0)
    }
}
fn project(
    tx: &ReadTx<'_>,
    s: &SessionSnapshot,
    mut receipt: TransferReceipt,
) -> Result<ReceiptInfo> {
    let mut blockers = vec![];
    let mut hidden = false;
    for group in [&mut receipt.source, &mut receipt.destination] {
        let mut visible = vec![];
        for a in group.drain(..) {
            if tx.visible_id(&a.key, s.apple_ok)?.is_some() {
                visible.push(a);
            } else {
                hidden = true;
            }
        }
        *group = visible;
    }
    if hidden {
        receipt.signatures.clear();
        blockers.push("写真の可視性を確認して一覧を更新してください。".into());
    } else {
        blockers = receipt.move_blockers();
    }
    if !s.ready || s.busy || s.gate.library_blocked || s.immich.is_none() {
        blockers.push("接続または処理状態を確認してください".into());
    }
    let remote = if receipt.destination_provider == Provider::Immich {
        Some(&receipt.destination_scope)
    } else {
        receipt
            .source
            .iter()
            .find(|a| a.key.provider == Provider::Immich)
            .map(|a| &a.key.scope)
    };
    if let (Some(scope), Some((active, _))) = (remote, &s.immich)
        && active != scope
    {
        blockers.push("転送時と Immich の接続先が異なります".into());
    }
    Ok(ReceiptInfo {
        receipt: Some(receipt),
        move_blockers: blockers,
    })
}
impl ReceiptDetail {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<ReceiptInfo> {
        match tx.receipt(&self.id)? {
            Some(r) => project(tx, s, r.value),
            None => Ok(ReceiptInfo {
                receipt: None,
                move_blockers: vec![],
            }),
        }
    }
}
impl Receipts {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<ReceiptSummary>> {
        bounded(self.limit, 100)?;
        tx.transfer_history(
            self.after.as_ref().map(|a| (a.created_at, a.id.as_str())),
            self.limit,
        )?
        .into_iter()
        .map(|r| {
            let ReceiptInfo {
                receipt,
                move_blockers,
            } = project(tx, s, r)?;
            let r = receipt.ok_or(StoreError::Storage)?;
            Ok(ReceiptSummary {
                id: r.id,
                created_at: r.created_at,
                phase: r.phase,
                intent: r.intent,
                sources: u32::try_from(r.source.len()).map_err(|_| StoreError::Invalid)?,
                destinations: u32::try_from(r.destination.len())
                    .map_err(|_| StoreError::Invalid)?,
                names: r
                    .source
                    .iter()
                    .chain(&r.destination)
                    .take(3)
                    .map(|a| a.name.clone())
                    .collect(),
                move_blockers,
            })
        })
        .collect()
    }
}
use crate::{
    amazon::UploadRecord,
    apple_visibility::AppleVisibilityOperation,
    editing::PendingEditPaste,
    external_import::ImportJournal,
    immich::{PendingUpload, UploadIntent},
    immich_live_writes::{Batch, UnstartedClosure},
    immich_visibility::ImmichVisibilityOperation,
    metadata::MetadataRecord,
    trash::{AppleTrashOperation, TrashOperation},
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppleTrashSummary {
    pub id: String,
    pub count: u32,
    pub names: Vec<String>,
    pub outcome: crate::trash::AppleTrashOutcome,
    pub visibility: Option<crate::trash::AppleTrashVisibility>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalWindow {
    pub rows: Vec<JournalEntry>,
    pub next: Option<i64>,
}

fn apple_trash(
    tx: &ReadTx<'_>,
    session: &SessionSnapshot,
    op: AppleTrashOperation,
) -> Result<Option<HistoryRecord>> {
    let mut names = Vec::new();
    for asset in &op.assets {
        if protected(tx, &asset.key)? {
            return Ok(None);
        }
        if names.len() < 3 {
            names.push(
                if session.apple_ok && tx.visible_id(&asset.key, true)?.is_some() {
                    asset.name.chars().take(96).collect()
                } else {
                    "非公開の写真".into()
                },
            );
        }
    }
    Ok(Some(HistoryRecord::AppleTrash(Box::new(
        AppleTrashSummary {
            id: op.id,
            count: u32::try_from(op.assets.len()).map_err(|_| StoreError::Invalid)?,
            names,
            outcome: op.outcome,
            visibility: op.visibility,
        },
    ))))
}

impl JournalPage {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<Vec<JournalEntry>> {
        Ok(self.window(tx, session, seq)?.rows)
    }

    fn collect<R: suwop_repository::journal::JournalRecord>(
        &self,
        tx: &ReadTx<'_>,
        mut project: impl FnMut(R) -> Result<Option<HistoryRecord>>,
    ) -> Result<JournalWindow> {
        bounded(self.limit, 100)?;
        let mut rows: Vec<JournalEntry> = Vec::new();
        let mut after = self.after;
        // Bound projection work even when every record is hidden. The cursor
        // advances past inspected rows, including on an empty visible page.
        let mut budget = 100;
        loop {
            if budget == 0 {
                return Ok(JournalWindow { rows, next: after });
            }
            let batch = tx.history::<R>(after, budget.min(25))?;
            budget -= u32::try_from(batch.len()).map_err(|_| StoreError::Invalid)?;
            if batch.is_empty() {
                return Ok(JournalWindow { rows, next: None });
            }
            for (ordinal, value) in batch {
                after = Some(ordinal);
                let Some(record) = project(value)? else {
                    continue;
                };
                if rows.len() == self.limit as usize {
                    let next = rows.last().map(|r| r.ordinal);
                    return Ok(JournalWindow { rows, next });
                }
                rows.push(entry(tx, ordinal, record)?);
            }
        }
    }
}

macro_rules! histories {
    ($($name:ident($record:ty)),+) => {
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
        #[serde(rename_all = "camelCase")]
        pub enum HistoryFamily { $($name),+, AppleTrash }

        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
        #[serde(tag = "type", content = "data", deny_unknown_fields, rename_all = "camelCase")]
        pub enum HistoryRecord { $($name(Box<$record>)),+, AppleTrash(Box<AppleTrashSummary>) }

        impl JournalPage {
            pub fn window(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<JournalWindow> {
                match self.family {
                    $(HistoryFamily::$name => self.collect::<$record>(tx, |value| {
                        let record = HistoryRecord::$name(Box::new(value));
                        Ok(record.present(tx,s)?.then_some(record))
                    }),)+
                    HistoryFamily::AppleTrash => self.collect(tx, |value| apple_trash(tx,s,value)),
                }
            }
        }
    };
}
histories!(
    Import(ImportJournal),
    Metadata(MetadataRecord),
    Live(Batch),
    Closure(UnstartedClosure),
    Amazon(UploadRecord),
    ImmichVisibility(ImmichVisibilityOperation),
    AppleVisibility(AppleVisibilityOperation),
    EditPaste(PendingEditPaste),
    PendingUpload(PendingUpload),
    UploadIntent(UploadIntent),
    Trash(TrashOperation)
);
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ImportReadback {
    pub id: String,
    pub operation: String,
    pub keys: Vec<AssetKey>,
}

impl ImportReadback {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<ImportJournal> {
        let row = tx
            .journal::<ImportJournal>(&self.id)?
            .ok_or(StoreError::Stale)?
            .value;
        if row.staging_operation != self.operation
            || row.destination != Provider::Apple
            || row.destination_scope != library::roster(tx, s)?.apple_scope
            || row.phase != crate::external_import::ImportPhase::Submitting
            || row.created != Some(true)
            || self.keys.is_empty()
            || row.destination_keys != self.keys
            || self
                .keys
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != self.keys.len()
        {
            return Err(StoreError::Stale);
        }
        for key in self.keys.iter().chain(&row.source_keys) {
            if protected(tx, key)? {
                return Err(StoreError::Stale);
            }
        }
        Ok(row)
    }
}
fn protected(tx: &ReadTx<'_>, key: &AssetKey) -> Result<bool> {
    Ok(tx
        .fences(std::slice::from_ref(key))?
        .iter()
        .any(|(_, kind)| *kind == suwop_repository::fences::FenceKind::AppProtected))
}
impl HistoryRecord {
    fn present(&self, tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<bool> {
        let visible = |key: &AssetKey| tx.visible_id(key, s.apple_ok).map(|id| id.is_some());
        match self {
            Self::AppleVisibility(row) => {
                for target in &row.targets {
                    if protected(tx, &target.key)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Self::Metadata(m) => {
                for key in &m.keys {
                    // Native readback does not publish tentative edits to the history UI.
                    if !visible(key)?
                        || tx.session_held(
                            suwop_repository::fences::FenceKind::MetadataInFlight,
                            key,
                        )?
                    {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Self::Import(i) => {
                for key in &i.source_keys {
                    if !visible(key)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Self::EditPaste(p) => visible(&p.key),
            Self::PendingUpload(p) => visible(&p.source.key),
            Self::UploadIntent(p) => visible(&p.source.key),
            Self::Amazon(a) => {
                let Some(r) = tx.receipt(&a.receipt_id)? else {
                    return Ok(false);
                };
                for src in r.value.source {
                    if !visible(&src.key)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(true),
        }
    }
}

fn entry(tx: &ReadTx<'_>, ordinal: i64, record: HistoryRecord) -> Result<JournalEntry> {
    let mut row = JournalEntry {
        ordinal,
        record,
        photos_handoff: None,
        visibility: None,
        restore: None,
    };
    match &row.record {
        HistoryRecord::AppleVisibility(v) => {
            let history: Vec<_> = tx
                .related::<AppleVisibilityOperation>(v.targets.iter().map(|t| &t.key))?
                .into_iter()
                .map(|r| r.value)
                .collect();
            let summary = v.summary_with_history(&history);
            row.photos_handoff = Some(summary.photos_handoff);
            row.visibility = Some(summary);
        }
        HistoryRecord::Metadata(m) => {
            let history: Vec<_> = tx
                .related::<MetadataRecord>(&m.keys)?
                .into_iter()
                .map(|r| r.value)
                .collect();
            row.restore = Some(crate::metadata::availability_for(&history, m));
        }
        _ => {}
    }
    Ok(row)
}
