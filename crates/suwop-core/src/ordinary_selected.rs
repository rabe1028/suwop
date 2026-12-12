//! Ephemeral selected-original still presentation; never operation authority.
use crate::{domain::AssetKey, staged_image::StagedImageTicket};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum OrdinarySelectedImageKind {
    Thumbnail,
    Preview,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum OrdinarySelectedVisibility {
    Timeline,
    Archive,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrdinarySelectedPresentation {
    pub key: AssetKey,
    #[serde(rename = "proofID")]
    pub proof_id: String,
    pub generation: u64,
    pub current_visibility: OrdinarySelectedVisibility,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrdinarySelectedImageAccess {
    #[serde(rename = "requestID")]
    pub request_id: String,
    #[serde(rename = "sceneID")]
    pub scene_id: String,
    pub key: AssetKey,
    pub kind: OrdinarySelectedImageKind,
    #[serde(rename = "proofID")]
    pub proof_id: String,
    pub generation: u64,
    #[serde(rename = "stagedID")]
    pub staged_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrdinarySelectedImageRequest {
    #[serde(rename = "requestID")]
    pub request_id: String,
    #[serde(rename = "sceneID")]
    pub scene_id: String,
    pub key: AssetKey,
    pub kind: OrdinarySelectedImageKind,
    #[serde(rename = "proofID")]
    pub proof_id: String,
    pub generation: u64,
}
mod images;
mod proof;
pub(crate) use proof::VerifiedPresentation;
#[derive(Debug, Default)]
pub struct OrdinarySelectedModel {
    pub(crate) active_refresh: Option<u64>,
    pub(crate) refresh_sequence: u64,
    proofs: crate::session::SessionMap<VerifiedPresentation>,
    pending: std::collections::BTreeMap<
        (String, AssetKey, OrdinarySelectedImageKind),
        StagedImageTicket,
    >,
    images: Vec<OrdinarySelectedImageAccess>,
    used_requests: suwop_catalog::session::Rows,
}
pub(crate) fn proof_id(proof: &VerifiedPresentation) -> String {
    proof.proof_id.clone()
}
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn presentations(model: &crate::app::Model) -> Vec<OrdinarySelectedPresentation> {
    model
        .ordinary_selected
        .proofs
        .values()
        .filter(|p| p.current(model))
        .map(|p| OrdinarySelectedPresentation {
            key: p.asset.key.clone(),
            proof_id: proof_id(&p),
            generation: p.generation,
            current_visibility: if p.observation.visibility
                == crate::immich_visibility::ImmichVisibility::Timeline
            {
                OrdinarySelectedVisibility::Timeline
            } else {
                OrdinarySelectedVisibility::Archive
            },
        })
        .collect()
}
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn images(model: &crate::app::Model) -> Vec<OrdinarySelectedImageAccess> {
    model
        .ordinary_selected
        .images
        .iter()
        .filter(|image| {
            model
                .ordinary_selected
                .proofs
                .get(&image.key)
                .is_some_and(|p| p.current(model) && proof_id(&p) == image.proof_id)
        })
        .cloned()
        .collect()
}
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn public_library_from(
    model: &crate::app::Model,
    ordinary: &crate::v6::Rows,
    mut public: crate::privacy::PublishedLibrary,
) -> crate::privacy::PublishedLibrary {
    if model.ordinary_selected.proofs.is_empty() {
        return public;
    }
    let access = crate::privacy::ContentAccess::new(ordinary);
    let allowed = model
        .ordinary_selected
        .proofs
        .values()
        .filter(|p| p.current(model))
        .map(|p| p.asset.key.clone())
        .collect::<std::collections::BTreeSet<_>>();
    for proof in model
        .ordinary_selected
        .proofs
        .values()
        .filter(|p| p.current(model) && access.can_present(&p.asset.key, &allowed))
    {
        if let Some(snapshot) = public.snapshots.iter_mut().find(|s| {
            s.provider == crate::domain::Provider::Immich
                && s.scope == proof.scope
                && s.access == crate::domain::ScanAccess::Full
        }) {
            snapshot.assets.retain(|a| a.key != proof.asset.key);
            snapshot.assets.push(proof.asset.clone());
        }
    }
    public
}
fn install(model: &mut crate::app::Model, proofs: &suwop_catalog::session::Rows) {
    let mut after = 0;
    while let Ok(page) = proofs.page::<VerifiedPresentation>(after) {
        if page.is_empty() {
            break;
        }
        for (cursor, mut proof) in page {
            after = cursor;
            if model
                .ordinary_generation
                .load(std::sync::atomic::Ordering::SeqCst)
                != proof.generation.wrapping_add(1)
            {
                continue;
            }
            proof.generation = proof.generation.wrapping_add(1);
            if proof.current(model)
                && model
                    .catalog
                    .write(|tx| tx.grant_key_presentation(&proof.asset.key, true))
                    .is_ok()
            {
                model
                    .ordinary_selected
                    .proofs
                    .insert(&proof.asset.key, &proof);
            }
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn pending(model: &crate::app::Model) -> Vec<OrdinarySelectedImageRequest> {
    model
        .ordinary_selected
        .pending
        .iter()
        .filter_map(|((_, key, kind), t)| {
            let crate::staged_image::StagedImageAuthority::OrdinarySelected(authority) =
                &t.authority
            else {
                return None;
            };
            let proof = model.ordinary_selected.proofs.get(key)?;
            (proof.current(model) && proof_id(&proof) == authority.proof_id).then(|| {
                OrdinarySelectedImageRequest {
                    request_id: t.request_id.clone(),
                    scene_id: t.scene_id.clone(),
                    key: key.clone(),
                    kind: *kind,
                    proof_id: authority.proof_id.clone(),
                    generation: t.generation,
                }
            })
        })
        .collect()
}

pub(crate) use images::{reconcile, reconcile_current, update};

#[cfg(test)]
pub(crate) fn security_differs(before: &crate::v6::Rows, after: &crate::v6::Rows) -> bool {
    crate::immich_live_writes::security_differs(before, after)
        || serde_json::to_value(&before.protected_entries).ok()
            != serde_json::to_value(&after.protected_entries).ok()
        || serde_json::to_value(&before.immich_visibility_operations).ok()
            != serde_json::to_value(&after.immich_visibility_operations).ok()
}
#[derive(Clone, Debug)]
pub struct RefreshOrigin {
    revision: Option<i64>,
    session: Option<(String, String, String)>,
    connection: Option<serde_json::Value>,
    apple_scope: String,
}
impl RefreshOrigin {
    pub(crate) fn capture(model: &crate::app::Model) -> Self {
        Self {
            revision: model.catalog.read(crate::journal_store::live_revision).ok(),
            session: Self::identity(model.session.as_ref()),
            connection: model
                .roster()
                .connection
                .as_ref()
                .and_then(|c| serde_json::to_value(c).ok()),
            apple_scope: model.roster().apple_scope.clone(),
        }
    }
    fn identity(session: Option<&crate::immich::Session>) -> Option<(String, String, String)> {
        session.map(|s| (s.endpoint.clone(), s.scope.clone(), s.user_id.clone()))
    }
    fn accepts(&self, model: &crate::app::Model, result: &crate::workflow::Outcome) -> bool {
        // A refresh may publish its authenticated session with a Limited subset
        // before completion. The refresh id/generation still fence stale work;
        // initial connections must additionally match the configured endpoint below.
        let current = Self::identity(model.session.as_ref());
        let published_initial =
            self.session.is_none() && current == Self::identity(result.session.as_ref());
        if (self.session != current && !published_initial)
            || self.connection
                != model
                    .roster()
                    .connection
                    .as_ref()
                    .and_then(|c| serde_json::to_value(c).ok())
            || self.apple_scope != model.roster().apple_scope
        {
            return false;
        }
        if self.session.is_some() {
            return self.session == Self::identity(result.session.as_ref());
        }
        let Some(session) = result.session.as_ref() else {
            return true;
        };
        model.roster().connection.as_ref().is_some_and(|c| {
            crate::immich::endpoint(&c.address, c.allow_http).is_ok_and(|endpoint| {
                session.endpoint == endpoint
                    && !session.user_id.is_empty()
                    && session.scope == format!("{}#{}", endpoint, session.user_id)
            })
        })
    }
}
pub(crate) fn finish_refresh(
    model: &mut crate::app::Model,
    result: Box<crate::workflow::Outcome>,
    expected_generation: u64,
    refresh_id: u64,
    origin: &RefreshOrigin,
) -> crux_core::Command<crate::app::Effect, crate::app::Event> {
    use crate::app::{Gate, PersistenceUncertainty};

    let owns = model.ordinary_selected.active_refresh == Some(refresh_id);
    let security_changed = model
        .catalog
        .read(crate::journal_store::live_revision)
        .map_or(true, |revision| Some(revision) != origin.revision);
    let admitted = owns
        && !security_changed
        && model
            .ordinary_generation
            .load(std::sync::atomic::Ordering::SeqCst)
            == expected_generation
        && origin.accepts(model, &result)
        && !model.write_gate().blocks(Gate::OrdinarySelected);
    if !admitted {
        if result.refresh_committed && security_changed {
            model.set_persistence_uncertain(PersistenceUncertainty::ImmichVisibility, true);
        }
        if owns {
            model.ordinary_selected.active_refresh = None;
            model.busy = false;
            model.apple_scan_preview = None;
            model.error = Some(
                "更新中に写真へのアクセスが変わりました。保存状態を確認してから更新してください。"
                    .into(),
            );
        }
        return reconcile_current(model);
    }
    model.ordinary_selected.active_refresh = None;
    let success = result.error.is_none();
    let command = crux_core::App::update(
        &crate::app::Suwop,
        crate::app::Event::Finished {
            ready: result.ready,
            session: result.session,
            status: result.status,
            error: result.error,
            preview_to_select: result.preview_to_select,
        },
        model,
    );
    if success {
        install(model, &result.ordinary_selected);
    }
    command
}

pub(crate) fn generation(model: &crate::app::Model) -> u64 {
    model
        .ordinary_generation
        .load(std::sync::atomic::Ordering::SeqCst)
}
