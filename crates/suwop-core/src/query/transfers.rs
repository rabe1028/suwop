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
        tx.recent_receipts(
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
macro_rules! histories {
    ($($name:ident($record:ty)),+) => {
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
        #[serde(rename_all = "camelCase")]
        pub enum HistoryFamily { $($name),+ }

        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
        #[serde(tag = "type", content = "data", deny_unknown_fields, rename_all = "camelCase")]
        pub enum HistoryRecord { $($name(Box<$record>)),+ }

        impl JournalPage {
            pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<Vec<JournalEntry>> {
                bounded(self.limit, 100)?;
                let mut out = vec![];
                match self.family {
                    $(HistoryFamily::$name => {
                        for (ordinal, value) in tx.history::<$record>(self.after, self.limit)? {
                            let mut record = HistoryRecord::$name(Box::new(value));
                            if record.present(tx, s)? {
                                let photos_handoff = match &record {
                                HistoryRecord::AppleVisibility(row) => Some(row.summary().photos_handoff),
                                _ => None,
                            };
                            out.push(JournalEntry { ordinal, record, photos_handoff, visibility: None, restore: None });
                            }
                        }
                    }),+
                }
                project_history(&mut out);
                Ok(out)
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
    Trash(TrashOperation),
    AppleTrash(AppleTrashOperation)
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
        .any(|(_, kind)| *kind == suwop_catalog::fences::FenceKind::AppProtected))
}
impl HistoryRecord {
    fn present(&mut self, tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<bool> {
        let visible = |key: &AssetKey| tx.visible_id(key, s.apple_ok).map(|id| id.is_some());
        match self {
            Self::AppleTrash(row) => {
                for asset in &mut row.assets {
                    if protected(tx, &asset.key)? {
                        return Ok(false);
                    }
                    if !s.apple_ok || !visible(&asset.key)? {
                        asset.apple_visibility = crate::domain::AppleVisibility::Unknown;
                        crate::privacy::redact_details(asset);
                    }
                }
                Ok(true)
            }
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
                    if !visible(key)? {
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

fn project_history(rows: &mut [JournalEntry]) {
    let visibility: Vec<_> = rows
        .iter()
        .rev()
        .filter_map(|r| match &r.record {
            HistoryRecord::AppleVisibility(v) => Some(v.as_ref()),
            _ => None,
        })
        .cloned()
        .collect();
    let metadata: Vec<_> = rows
        .iter()
        .rev()
        .filter_map(|r| match &r.record {
            HistoryRecord::Metadata(m) => Some(m.as_ref()),
            _ => None,
        })
        .cloned()
        .collect();
    let mut restores = crate::metadata::restore_availability(&metadata)
        .into_iter()
        .rev();
    for row in rows {
        match &row.record {
            HistoryRecord::AppleVisibility(v) => {
                row.visibility = Some(v.summary_with_history(&visibility));
            }
            HistoryRecord::Metadata(_) => row.restore = restores.next(),
            _ => {}
        }
    }
}
