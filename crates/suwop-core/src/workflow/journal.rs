use super::Runtime;
use crate::{
    amazon::{UploadRecord, UploadRecordPhase},
    domain::{AssetKey, FileSignature, StoredAsset},
    immich::{PendingUpload, UploadIntent, UploadPhase},
    provider::{ImportWindow, Io},
};

/// The exact saved data one stage authorizes, compared structurally.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StageBinding {
    /// The Amazon record saved before its single POST.
    AmazonUpload(UploadRecord),
    AmazonResult {
        record: UploadRecord,
        node_id: Option<String>,
    },
    /// The Immich intent saved before its single POST.
    ImmichIntent {
        scope: String,
        token: String,
        source: AssetKey,
        signature: FileSignature,
    },
    ImmichIntentResult {
        scope: String,
        token: String,
    },
    /// The pending copy whose `MetadataStarted` was saved before its PUT.
    ImmichMetadata(AssetKey),
    ImmichPendingRemoved(AssetKey),
}

impl StageBinding {
    pub(crate) fn immich_intent(intent: &UploadIntent) -> Self {
        Self::ImmichIntent {
            scope: intent.scope.clone(),
            token: intent.token.clone(),
            source: intent.source.key.clone(),
            signature: intent.signature.clone(),
        }
    }
}

/// Proof that one journal stage was durably saved. It cannot be cloned, so a
/// save authorizes one submission and is never reused for another plan.
#[derive(Debug)]
pub(crate) struct DurableStage {
    binding: StageBinding,
}

impl DurableStage {
    pub(crate) fn authorize(self, expected: &StageBinding) -> Result<(), String> {
        if self.binding == *expected {
            Ok(())
        } else {
            Err("保存した段階と実行する操作が一致しません。書込みは開始しません。".into())
        }
    }
}

#[derive(Debug)]
pub(crate) enum JournalChange {
    AmazonUpload(UploadRecord),
    /// Definite non-storage: remove exactly this unsent-or-refused record.
    AmazonRelease(UploadRecord),
    AmazonCreated {
        record: UploadRecord,
        node_id: String,
    },
    AmazonVerified(UploadRecord),
    ImmichIntent(UploadIntent),
    ImmichIntentRemoved {
        scope: String,
        token: String,
    },
    ImmichIntentPromoted {
        token: String,
        pending: PendingUpload,
    },
    ImmichMetadataStarted(AssetKey),
    ImmichPendingRemoved(AssetKey),
}

impl JournalChange {
    fn binding(&self) -> StageBinding {
        match self {
            Self::AmazonUpload(record) => StageBinding::AmazonUpload(record.clone()),
            Self::AmazonRelease(record) | Self::AmazonVerified(record) => {
                StageBinding::AmazonResult {
                    record: record.clone(),
                    node_id: None,
                }
            }
            Self::AmazonCreated { record, node_id } => StageBinding::AmazonResult {
                record: record.clone(),
                node_id: Some(node_id.clone()),
            },
            Self::ImmichIntent(intent) => StageBinding::immich_intent(intent),
            Self::ImmichIntentRemoved { scope, token } => StageBinding::ImmichIntentResult {
                scope: scope.clone(),
                token: token.clone(),
            },
            Self::ImmichIntentPromoted { token, pending } => StageBinding::ImmichIntentResult {
                scope: pending.key.scope.clone(),
                token: token.clone(),
            },
            Self::ImmichMetadataStarted(key) => StageBinding::ImmichMetadata(key.clone()),
            Self::ImmichPendingRemoved(key) => StageBinding::ImmichPendingRemoved(key.clone()),
        }
    }
}

/// The one saved Amazon record equal to `record` in the expected phase.
fn amazon_position(
    records: &[UploadRecord],
    record: &UploadRecord,
    phase: UploadRecordPhase,
) -> Result<usize, String> {
    let positions: Vec<_> = records
        .iter()
        .enumerate()
        .filter(|(_, r)| *r == record)
        .map(|(i, _)| i)
        .collect();
    match positions.as_slice() {
        [index] if record.phase() == phase => Ok(*index),
        _ => Err("Amazon Photosの転送記録を確認できません。書込みは再送しません。".into()),
    }
}

impl Runtime<'_> {
    pub(super) fn persist_stage(&mut self, change: JournalChange) -> Result<DurableStage, String> {
        use crate::journal_store::{ERROR, failure};
        let binding = change.binding();
        let rows = &mut self.state.amazon_uploads;
        let intents = &mut self.state.upload_intents;
        let copies = &mut self.state.pending_uploads;
        let fail = |e| failure(&self.access, e);
        let c = &self.catalog;
        let rev = &mut self.revisions;
        match change {
            JournalChange::AmazonUpload(r) => {
                rev.save(c, &r, true, &[]).map_err(fail)?;
                rows.push(r);
            }
            JournalChange::AmazonRelease(r) => {
                let i = amazon_position(rows, &r, UploadRecordPhase::Submitting)?;
                rev.remove(c, &r, &[]).map_err(fail)?;
                rows.remove(i);
            }
            JournalChange::AmazonCreated {
                mut record,
                node_id,
            } => {
                let i = amazon_position(rows, &record, UploadRecordPhase::Submitting)?;
                record.node_id = Some(node_id);
                rev.save(c, &record, false, &[]).map_err(fail)?;
                rows[i] = record;
            }
            JournalChange::AmazonVerified(mut r) => {
                let i = amazon_position(rows, &r, UploadRecordPhase::Created)?;
                r.verified = true;
                rev.save(c, &r, false, &[]).map_err(fail)?;
                rows[i] = r;
            }
            JournalChange::ImmichIntent(r) => {
                rev.save(c, &r, true, &[]).map_err(fail)?;
                intents.push(r);
            }
            JournalChange::ImmichIntentRemoved { scope, token } => {
                let i = intents
                    .iter()
                    .position(|r| r.token == token && r.scope == scope)
                    .ok_or(ERROR)?;
                rev.remove(c, &intents[i], &[]).map_err(fail)?;
                intents.remove(i);
            }
            JournalChange::ImmichIntentPromoted { token, pending } => {
                let i = intents.iter().position(|r| r.token == token).ok_or(ERROR)?;
                rev.promote(c, &intents[i], &pending).map_err(fail)?;
                intents.remove(i);
                copies.push(pending);
            }
            JournalChange::ImmichMetadataStarted(key) => {
                let entry = copies.iter_mut().find(|r| r.key == key).ok_or(ERROR)?;
                let mut next = entry.clone();
                next.phase = UploadPhase::MetadataStarted;
                rev.save(c, &next, true, &[]).map_err(fail)?;
                *entry = next;
            }
            JournalChange::ImmichPendingRemoved(key) => {
                let i = copies.iter().position(|r| r.key == key).ok_or(ERROR)?;
                rev.remove(c, &copies[i], &[]).map_err(fail)?;
                copies.remove(i);
            }
        }
        Ok(DurableStage { binding })
    }
}

impl ImportWindow for Runtime<'_> {
    fn upload_intents(&self) -> Vec<UploadIntent> {
        self.state.upload_intents.clone()
    }

    fn pending_uploads(&self) -> Vec<PendingUpload> {
        self.state.pending_uploads.clone()
    }

    fn amazon_uploads(&self) -> Vec<UploadRecord> {
        self.state.amazon_uploads.clone()
    }

    fn cataloged(&self, key: &AssetKey) -> Option<StoredAsset> {
        self.state
            .snapshots
            .iter()
            .flat_map(|s| &s.assets)
            .find(|a| a.key == *key)
            .cloned()
    }

    fn work_directory(&self, name: &str) -> Result<String, String> {
        self.directory(name)
    }

    fn check_destination(&self, keys: &[AssetKey]) -> Result<(), String> {
        if let Some(destination) = &self.scoped_import {
            self.check_content_keys(keys)?;
            let key = self.check_key_fences(keys)?;
            if key.provider != destination.provider || key.scope != destination.scope {
                return Err("転送先アカウントが一致しません。".into());
            }
            return Ok(());
        }
        self.check_keys(keys).map(|_| ())
    }

    fn check_source(&self, source: &StoredAsset) -> Result<(), String> {
        self.check_content_generation(std::slice::from_ref(&source.key))?;
        self.check_transfer_trash(std::slice::from_ref(source), None)
    }

    fn stage(&mut self, change: JournalChange) -> Io<'_, DurableStage> {
        Box::pin(async move { self.persist_stage(change) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Provider, TransferIntent, TransferPhase, TransferReceipt};

    fn receipt(id: &str, phase: TransferPhase) -> TransferReceipt {
        TransferReceipt {
            id: id.into(),
            created_at: 1.0,
            phase,
            intent: TransferIntent::Move,
            source: vec![],
            destination: vec![],
            destination_provider: Provider::Immich,
            destination_scope: "remote".into(),
            signatures: std::collections::BTreeSet::new(),
        }
    }

    #[test]
    fn a_saved_stage_authorizes_only_its_own_complete_plan()
    -> Result<(), Box<dyn std::error::Error>> {
        let c = suwop_catalog::Catalog::open_temp()?;
        let mut saved = receipt("receipt", TransferPhase::Copying);
        saved.source.push(serde_json::from_value(serde_json::json!({
            "key":{"provider":"apple","scope":"apple","assetID":"a"},"name":"a","revision":"1","resources":[],"isFavorite":false,"inventoryComplete":true,"isOffline":false,"deletionBlockers":[]
        }))?);
        saved.signatures.insert(FileSignature {
            sha256: "a".repeat(64),
            bytes: 1,
        });
        let stage = c.persist_receipt(&saved, None)?;
        saved.destination_scope = "another".into();
        assert!(stage.authorize_receipt(&saved).is_err());
        Ok(())
    }
}
