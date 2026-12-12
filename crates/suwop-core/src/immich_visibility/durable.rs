use super::{VisibilityCompletion, workflow::invalidate_remote};
use crate::{
    app::{Effect, Event, Model},
    immich_archive::{self, RecoveryProof},
    immich_locked::{VisibilitySession, clear_selected_read_proofs},
};
use crux_core::Command;

use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Debug, Default)]
pub struct DurableOperationModel {
    pub archive: DurableOperationState,
    pub visibility: DurableOperationState,
    pub(crate) used_ids: BTreeSet<String>,
}

#[derive(Debug, Default)]
pub struct DurableOperationState {
    pub(crate) generation: Arc<AtomicU64>,
    pub message: Option<String>,
}

impl DurableOperationState {
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum RecoveryRequest<'a> {
    Archive {
        scene_id: &'a str,
    },
    Locked {
        grant_id: &'a str,
        scene_id: &'a str,
    },
}

pub(crate) enum RecoveryReadback {
    Archive {
        generation: Arc<AtomicU64>,
        expected: u64,
        proof: Option<Box<RecoveryProof>>,
        scope: Option<String>,
    },
    Locked(Box<VisibilitySession>),
}

impl RecoveryReadback {
    fn accept(&self, c: &suwop_catalog::Catalog) -> bool {
        match self {
            Self::Archive {
                generation,
                expected,
                proof,
                scope,
            } => {
                generation.load(Ordering::SeqCst) == *expected
                    && proof
                        .as_ref()
                        .is_some_and(|p| scope.as_deref() == Some(&p.scope) && p.matches(c))
            }
            Self::Locked(capability) => capability.valid().is_ok(),
        }
    }
}

pub(crate) fn recover(model: &mut Model, request: RecoveryRequest<'_>) -> Command<Effect, Event> {
    if model.busy {
        return Command::done();
    }
    let readback = match request {
        RecoveryRequest::Archive { scene_id } => immich_archive::recovery_readback(model, scene_id),
        RecoveryRequest::Locked { grant_id, scene_id } => {
            super::recovery_readback(model, grant_id, scene_id)
        }
    };
    let Some(readback) = readback else {
        return Command::done();
    };
    clear_selected_read_proofs(model);
    model.busy = true;
    let catalog = model.catalog.clone();
    let mut state = model.state.clone();
    Command::new(move |ctx| async move {
        let uncertain = !readback.accept(&catalog)
            || crate::journal_store::Revisions::default()
                .load(&catalog, &mut state)
                .is_err();
        if !uncertain {
            invalidate_remote(&mut state);
        }
        ctx.send_event(Event::ImmichVisibilityFinished {
            result: VisibilityCompletion {
                selected_projection: None,
                recovery_proof: None,
                projection: None,
                state,
                uncertain,
                status: if uncertain {
                    "保存状態を確認できません。変更せず再度確認してください。"
                } else {
                    "保存状態を確認しました。写真一覧を更新してください。"
                }
                .into(),
            },
        });
    })
}
