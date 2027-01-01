use super::{Model, Suwop, ordinary_revision};
use crate::{
    domain::{AssetKey, Provider},
    immich_visibility::ImmichVisibility,
    session::SessionSnapshot,
    trash::TrashItem,
};
use std::sync::atomic::Ordering::SeqCst;
use suwop_repository::{ReadTx, StoreError, fences::FenceKind};

impl Suwop {
    /// Separate from the ordinary membership, so that no other read or write of the library
    /// accepts a photo from the trash.
    #[must_use]
    pub fn trash_content_membership(
        model: &Model,
        requested: &[AssetKey],
    ) -> Option<(Vec<AssetKey>, String)> {
        let generation = model.ordinary_generation.load(SeqCst);
        let session = SessionSnapshot::from_model(model);
        let keys = model
            .catalog
            .read(|tx| {
                let mut allowed = Vec::new();
                for key in requested {
                    if in_verified_trash(&session, key) && shown_before_deletion(tx, key)? {
                        allowed.push(key.clone());
                    }
                }
                Ok(allowed)
            })
            .ok()?;
        (model.ordinary_generation.load(SeqCst) == generation).then(|| {
            (
                keys,
                ordinary_revision(model.session.as_ref().map(|s| s.scope.as_str()), generation),
            )
        })
    }
}

/// The listing of the library is no condition: every change of the trash withdraws it,
/// and only the trash is read again afterwards.
fn in_verified_trash(session: &SessionSnapshot, key: &AssetKey) -> bool {
    session.ready
        && key.provider == Provider::Immich
        && session.verified_trash.as_ref() == Some(&key.scope)
}

fn shown_before_deletion(tx: &ReadTx<'_>, key: &AssetKey) -> Result<bool, StoreError> {
    let private = tx
        .fences(std::slice::from_ref(key))?
        .iter()
        .any(|(_, kind)| {
            matches!(
                kind,
                FenceKind::AppProtected | FenceKind::LiveHeld | FenceKind::ImmichVisibility
            )
        });
    Ok(!private
        && tx
            .trash_item::<TrashItem>(key)
            .is_ok_and(|item| item.asset.immich_visibility == Some(ImmichVisibility::Timeline)))
}
