//! A fresh authenticated selected-original read exception; never durable authority.
use super::{AssetKey, DedicatedSession, ERROR, Model, Value, current, epoch};
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct SelectedReadProof {
    pub operation: crate::immich_visibility::ImmichVisibilityOperation,
    pub observation: crate::immich_visibility::SelectedVisibilityObservation,
    pub grant_id: String,
    pub scene_id: String,
    pub generation: u64,
    pub revision: String,
}
pub(super) fn current_selected_read(model: &Model, key: &AssetKey) -> bool {
    let Some(open) = model.immich_locked.open() else {
        return false;
    };
    let Some(proof) = open.selected_reads.get(key) else {
        return false;
    };
    current(model)
        && proof.observation.visibility == crate::immich_visibility::ImmichVisibility::Locked
        && proof.observation.configuration_digest.is_some()
        && open.grant_id == proof.grant_id
        && open.scene_id == proof.scene_id
        && epoch(&model.immich_locked) == proof.generation
        && open
            .entries
            .get(&key.asset_id)
            .is_some_and(|entry| entry.asset.key == *key && entry.asset.revision == proof.revision)
        && model.visibility(key).iter().any(|operation| {
            operation.id == proof.operation.id
                && operation.key == *key
                && operation.kind == proof.operation.kind
                && operation.scope == proof.operation.scope
                && operation.witness_digest == proof.operation.witness_digest
                && operation.outcome == proof.operation.outcome
                && operation.observation == proof.operation.observation
                && operation.from == proof.operation.from
                && operation.to == proof.operation.to
                && operation.selected_observation.as_ref() == Some(&proof.observation)
        })
}
impl SelectedReadProof {
    pub(super) fn verify(&self, value: &Value, session: &DedicatedSession) -> Result<(), String> {
        let current = crate::immich_visibility::selected_facts(
            value,
            &self.operation,
            &session.ordinary.user_id,
        )?;
        if current.observation.visibility != crate::immich_visibility::ImmichVisibility::Locked
            || current.observation != self.observation
        {
            return Err(ERROR.into());
        }
        Ok(())
    }
}
pub(crate) fn clear_selected_read_proofs(model: &mut Model) {
    if let Some(open) = model.immich_locked.open_mut() {
        for key in open
            .selected_reads
            .values()
            .map(|p| p.operation.key)
            .collect::<Vec<_>>()
        {
            open.clear_key_image(&key);
        }
    }
}
