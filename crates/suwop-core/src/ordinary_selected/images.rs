use super::{
    OrdinarySelectedImageAccess, OrdinarySelectedImageKind, VerifiedPresentation, proof_id,
};
use crate::{
    app::{Context, Effect, Event, Model, ShellOperation, io},
    domain::AssetKey,
    immich::{OrdinaryContentAuthorization, OrdinaryContentPurpose, Session},
    staged_image::{
        self, OrdinarySelectedImageAuthority, StagedImageAuthority, StagedImageAuthorityKind,
        StagedImageTicket, Store,
    },
};
use crux_core::Command;
use std::sync::atomic::{AtomicU64, Ordering};
type Slot = (String, AssetKey, OrdinarySelectedImageKind);
fn slot(t: &StagedImageTicket, kind: OrdinarySelectedImageKind) -> Slot {
    (t.scene_id.clone(), t.key.clone(), kind)
}
async fn fresh(
    ctx: &Context,
    session: &Session,
    proof: &VerifiedPresentation,
    generation: &AtomicU64,
) -> Result<(), String> {
    let check = || {
        if generation.load(Ordering::SeqCst) == proof.generation {
            Ok(())
        } else {
            Err("写真へのアクセスが変わりました。".to_string())
        }
    };
    check()?;
    let mut request = session.request(&format!("assets/{}", proof.asset.key.asset_id), "GET", None);
    request.ordinary_content_authorization = Some(OrdinaryContentAuthorization {
        source_keys: vec![proof.asset.key.clone()],
        expected_revision: crate::app::ordinary_revision(Some(&session.scope), proof.generation),
        purpose: OrdinaryContentPurpose::SelectedPresentationMetadata,
    });
    let response: crate::immich::HttpResponse = io(ctx, ShellOperation::Http(request))
        .await
        .map_err(|_| "写真を確認できません。")?;
    check()?;
    crate::immich::check_status(response.status)?;
    proof.verify_raw(&response.body)
}
fn clear_key(model: &mut Model, key: &AssetKey) -> Command<Effect, Event> {
    if model
        .catalog
        .write(|tx| tx.grant_key_presentation(key, false))
        .is_err()
    {
        model.access.mark_uncertain();
    }
    model.ordinary_selected.proofs.remove(key);
    model
        .ordinary_selected
        .pending
        .retain(|(_, k, _), _| k != key);
    let old = std::mem::take(&mut model.ordinary_selected.images);
    let mut command = Command::done();
    for image in old {
        if image.key == *key {
            command = command.and(staged_image::release(
                StagedImageAuthorityKind::OrdinarySelected,
                image.staged_id,
            ));
        } else {
            model.ordinary_selected.images.push(image);
        }
    }
    command
}
fn cancel(model: &mut Model, scene: &str, request: Option<&str>) -> Command<Effect, Event> {
    model
        .ordinary_selected
        .pending
        .retain(|(s, _, _), t| s != scene || request.is_some_and(|r| t.request_id != r));
    let old = std::mem::take(&mut model.ordinary_selected.images);
    let mut command = Command::done();
    for image in old {
        if image.scene_id == scene && request.is_none_or(|r| image.request_id == r) {
            command = command.and(staged_image::release(
                StagedImageAuthorityKind::OrdinarySelected,
                image.staged_id,
            ));
        } else {
            model.ordinary_selected.images.push(image);
        }
    }
    command
}
fn admit(
    model: &Model,
    key: &AssetKey,
    scene: &str,
    id: &str,
    kind: OrdinarySelectedImageKind,
) -> Option<(VerifiedPresentation, Session, StagedImageTicket)> {
    let key = key.clone();
    let scene = scene.to_owned();
    let id = id.to_owned();
    if crate::immich::valid_id(&scene).is_err()
        || crate::immich::valid_id(&id).is_err()
        || model.ordinary_selected.used_requests.len() >= 4096
        || model.ordinary_selected.used_requests.contains(&id)
    {
        return None;
    }
    let superseded = |s: &str, k: &AssetKey, v: OrdinarySelectedImageKind| {
        s == scene && v == kind && (k == &key || kind == OrdinarySelectedImageKind::Preview)
    };
    let mut active = model
        .ordinary_selected
        .pending
        .keys()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    active.extend(
        model
            .ordinary_selected
            .images
            .iter()
            .map(|i| (i.scene_id.clone(), i.key.clone(), i.kind)),
    );
    active.retain(|(s, k, v)| !superseded(s, k, *v));
    active.insert((scene.clone(), key.clone(), kind));
    if active.len() > 256 {
        return None;
    }
    let proof = model
        .ordinary_selected
        .proofs
        .get(&key)
        .filter(|p| p.current(model))?;
    let session = model.session.clone()?;
    let mut remote = session
        .preview_request(&key.asset_id, kind == OrdinarySelectedImageKind::Preview)
        .ok()?;
    remote.ordinary_content_authorization = None;
    let ticket = StagedImageTicket {
        request_id: id.clone(),
        scene_id: scene.clone(),
        key: key.clone(),
        generation: proof.generation,
        expected_revision: proof.asset.revision.clone(),
        authority: StagedImageAuthority::OrdinarySelected(OrdinarySelectedImageAuthority {
            kind,
            proof_id: proof_id(&proof),
            request: remote,
        }),
    };
    Some((proof, session, ticket))
}
fn request(
    model: &mut Model,
    key: &AssetKey,
    scene: &str,
    id: String,
    kind: OrdinarySelectedImageKind,
) -> Command<Effect, Event> {
    let Some((proof, session, ticket)) = admit(model, key, scene, &id, kind) else {
        return Command::done();
    };
    let mut cleanup = Command::done();
    let old = model
        .ordinary_selected
        .pending
        .iter()
        .filter(|((s, k, v), _)| {
            s == scene && *v == kind && (k == key || kind == OrdinarySelectedImageKind::Preview)
        })
        .map(|(_, t)| t.request_id.clone())
        .collect::<Vec<_>>();
    for old in old {
        cleanup = cleanup.and(cancel(model, scene, Some(&old)));
    }
    let approved = model
        .ordinary_selected
        .images
        .iter()
        .filter(|t| {
            t.scene_id == scene
                && t.kind == kind
                && (&t.key == key || kind == OrdinarySelectedImageKind::Preview)
        })
        .map(|t| t.request_id.clone())
        .collect::<Vec<_>>();
    for old in approved {
        cleanup = cleanup.and(cancel(model, scene, Some(&old)));
    }
    if !model.ordinary_selected.used_requests.insert(id) {
        return cleanup;
    }
    model
        .ordinary_selected
        .pending
        .insert(slot(&ticket, kind), ticket.clone());
    let generation = model.ordinary_generation.clone();
    cleanup.and(staged_image::request(ticket, |ctx, ticket| async move {
        staged_image::read(
            &ctx,
            &ticket,
            fresh(&ctx, &session, &proof, &generation),
            async |(), result| {
                if !result.matches_read(&ticket) {
                    return Err("画像を確認できません。".into());
                }
                fresh(&ctx, &session, &proof, &generation)
                    .await
                    .map_err(|_| "写真の状態が変わりました。".into())
            },
        )
        .await
    }))
}

impl Store for OrdinarySelectedImageAuthority {
    fn current(&self, model: &Model, ticket: &StagedImageTicket) -> bool {
        model
            .ordinary_selected
            .proofs
            .get(&ticket.key)
            .is_some_and(|p| {
                p.current(model)
                    && proof_id(&p) == self.proof_id
                    && p.asset.revision == ticket.expected_revision
            })
            && model
                .ordinary_selected
                .pending
                .get(&slot(ticket, self.kind))
                .is_some_and(|p| p.request_id == ticket.request_id)
    }

    fn publish(
        &self,
        model: &Model,
        ticket: StagedImageTicket,
        staged_id: String,
    ) -> Option<Command<Effect, Event>> {
        let session = model.session.clone()?;
        let proof = model.ordinary_selected.proofs.get(&ticket.key)?.clone();
        let generation = model.ordinary_generation.clone();
        Some(staged_image::publish(
            ticket,
            staged_id,
            |ctx, _, matches| async move {
                matches && fresh(&ctx, &session, &proof, &generation).await.is_ok()
            },
        ))
    }

    fn install(&self, model: &mut Model, ticket: StagedImageTicket, staged_id: String) {
        model
            .ordinary_selected
            .pending
            .remove(&slot(&ticket, self.kind));
        model
            .ordinary_selected
            .images
            .push(OrdinarySelectedImageAccess {
                request_id: ticket.request_id,
                scene_id: ticket.scene_id,
                key: ticket.key,
                kind: self.kind,
                proof_id: self.proof_id.clone(),
                generation: ticket.generation,
                staged_id,
            });
    }

    fn read_failed(&self, model: &mut Model, ticket: &StagedImageTicket) -> Command<Effect, Event> {
        clear_key(model, &ticket.key)
    }

    fn publish_failed(
        &self,
        model: &mut Model,
        ticket: &StagedImageTicket,
        release: Command<Effect, Event>,
    ) -> Command<Effect, Event> {
        clear_key(model, &ticket.key).and(release)
    }
}

pub(crate) fn update(event: &Event, model: &mut Model) -> Option<Command<Effect, Event>> {
    Some(match event.clone() {
        Event::RequestOrdinarySelectedImage {
            key,
            scene_id,
            request_id,
            kind,
        } => request(model, &key, &scene_id, request_id, kind),
        Event::CancelOrdinarySelectedImage {
            scene_id,
            request_id,
        } => cancel(model, &scene_id, Some(&request_id)),
        Event::CloseOrdinarySelectedScene { scene_id } => cancel(model, &scene_id, None),
        _ => return None,
    })
}
pub(crate) fn reconcile(event: &Event, model: &mut Model) -> Command<Effect, Event> {
    reconcile_with(model, event.policy().revokes_selected_proofs)
}
pub(crate) fn reconcile_current(model: &mut Model) -> Command<Effect, Event> {
    reconcile_with(model, false)
}
fn reconcile_with(model: &mut Model, explicit: bool) -> Command<Effect, Event> {
    let mut command = Command::done();
    let mut after = 0;
    while let Ok(page) = model.ordinary_selected.proofs.page(after) {
        if page.is_empty() {
            break;
        }
        for (id, p) in page {
            after = id;
            if explicit || !p.current(model) {
                command = command.and(clear_key(model, &p.asset.key));
            }
        }
    }
    if model.ordinary_selected.proofs.is_empty() {
        model.ordinary_selected.used_requests.clear();
    }
    command
}
