//! One-way presentation boundary. This type is never accepted by persistence.
#[cfg(any(test, feature = "test-support"))]
use crate::domain::{FileSignature, PhotoResource, ResourceRole};
use crate::{
    app::ConnectionSettings,
    domain::{AssetKey, LibrarySnapshot, Provider, ScanAccess, StoredAsset, TransferReceipt},
    v6::Rows,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PublishedLibrary {
    #[serde(default)]
    pub amazon_connection: Option<crate::amazon::Connection>,
    #[serde(default)]
    pub amazon_connections: Vec<crate::amazon::Connection>,
    #[serde(default)]
    pub immich_connections: Vec<crate::connections::ImmichConnection>,
    #[serde(default)]
    pub connection_names: Vec<crate::connections::ConnectionName>,
    #[serde(default)]
    pub amazon_uploads: Vec<crate::amazon::UploadRecord>,
    pub apple_visibility_operations: Vec<crate::apple_visibility::AppleVisibilitySummary>,
    #[serde(default)]
    pub edit_clipboard: Option<crate::editing::EditClipboard>,
    #[serde(default)]
    pub pending_edit_pastes: Vec<crate::editing::PendingEditPaste>,
    pub schema_version: u32,
    pub apple_scope: String,
    pub connection: Option<ConnectionSettings>,
    #[serde(default)]
    pub snapshots: Vec<LibrarySnapshot>,
    #[serde(default)]
    pub receipts: Vec<TransferReceipt>,
    #[serde(default)]
    pub albums: Vec<crate::albums::AlbumSnapshot>,
    #[serde(default)]
    pub pending_uploads: Vec<crate::immich::PendingUpload>,
    #[serde(default)]
    pub upload_intents: Vec<crate::immich::UploadIntent>,
    #[serde(default)]
    pub trash: Option<crate::trash::TrashSnapshot>,
    #[serde(default)]
    pub pending_trash: Vec<crate::trash::TrashOperation>,
    #[serde(default)]
    pub pending_apple_trash: Vec<crate::trash::AppleTrashOperation>,
}

impl Rows {
    #[cfg(feature = "test-support")]
    pub(crate) fn presentation_snapshots(&self) -> Vec<LibrarySnapshot> {
        let access = ContentAccess::new(self);
        self.snapshots
            .iter()
            .cloned()
            .map(|mut s| {
                s.assets.retain(|a| access.visible(&a.key));
                s
            })
            .collect()
    }
}

/// Build exact current physical membership once; content-equivalent copies grant no access.
pub(crate) struct ContentAccess {
    visible: BTreeSet<AssetKey>,
    #[cfg(any(test, feature = "test-support"))]
    hidden: BTreeSet<AssetKey>,
    protected: BTreeSet<AssetKey>,
    #[cfg(any(test, feature = "test-support"))]
    app_protected: BTreeSet<AssetKey>,
    #[cfg(any(test, feature = "test-support"))]
    live_held: BTreeSet<AssetKey>,
}
impl ContentAccess {
    pub(crate) fn new(state: &Rows) -> Self {
        let mut visible = BTreeSet::new();
        let mut hidden = BTreeSet::new();
        let mut duplicates = BTreeSet::new();
        if let Some(snapshot) =
            LibrarySnapshot::unique_in_scope(&state.snapshots, Provider::Apple, &state.apple_scope)
            && snapshot.access != ScanAccess::Unavailable
        {
            let mut seen = BTreeSet::new();
            for asset in &snapshot.assets {
                if !seen.insert(asset.key.clone()) {
                    duplicates.insert(asset.key.clone());
                }
                if asset.apple_visibility == crate::domain::AppleVisibility::Hidden {
                    hidden.insert(asset.key.clone());
                }
                if asset.key.provider == Provider::Apple
                    && asset.key.scope == state.apple_scope
                    && asset.content_visible()
                {
                    visible.insert(asset.key.clone());
                }
            }
        }
        visible.retain(|k| {
            !duplicates.contains(k)
                && !state
                    .apple_visibility_operations
                    .iter()
                    .any(|o| o.fences(k))
        });
        hidden.retain(|k| !duplicates.contains(k));
        Self {
            #[cfg(any(test, feature = "test-support"))]
            live_held: crate::immich_live_writes::held_keys(state),
            #[cfg(any(test, feature = "test-support"))]
            app_protected: state
                .protected_entries
                .iter()
                .map(|e| e.key.clone())
                .collect(),
            visible,
            #[cfg(any(test, feature = "test-support"))]
            hidden,
            protected: state
                .protected_entries
                .iter()
                .map(|e| e.key.clone())
                .chain(crate::immich_live_writes::held_keys(state))
                .chain(state.metadata_intent_holds.iter().cloned())
                .chain(
                    state
                        .immich_visibility_operations
                        .iter()
                        .filter(|o| crate::immich_visibility::fences(state, &o.key))
                        .map(|o| o.key.clone()),
                )
                .collect(),
        }
    }
    pub(crate) fn visible(&self, key: &AssetKey) -> bool {
        self.can_operate(key)
    }
    pub(crate) fn can_operate(&self, key: &AssetKey) -> bool {
        !self.protected.contains(key)
            && (key.provider != Provider::Apple || self.visible.contains(key))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn can_present(&self, key: &AssetKey, presentation: &BTreeSet<AssetKey>) -> bool {
        !self.app_protected.contains(key)
            && !self.live_held.contains(key)
            && (self.can_operate(key) || presentation.contains(key))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn receipt_visible(&self, receipt: &TransferReceipt) -> bool {
        receipt
            .source
            .iter()
            .chain(&receipt.destination)
            .all(|asset| self.visible(&asset.key))
    }
}

#[cfg(any(test, feature = "test-support"))]
fn omit_protected_records(state: &mut Rows, access: &ContentAccess) {
    let protected = |key: &AssetKey| access.protected.contains(key);
    // An upload journal record belongs to its receipt; omit it with that receipt.
    // Only this published copy changes; the canonical journal keeps the fence.
    let omitted_receipts: BTreeSet<String> = state
        .receipts
        .iter()
        .filter(|r| {
            r.source
                .iter()
                .chain(&r.destination)
                .any(|a| protected(&a.key))
        })
        .map(|r| r.id.clone())
        .collect();
    state
        .amazon_uploads
        .retain(|u| !omitted_receipts.contains(&u.receipt_id));
    state.receipts.retain(|r| {
        !r.source
            .iter()
            .chain(&r.destination)
            .any(|a| protected(&a.key))
    });
    state
        .pending_uploads
        .retain(|u| !protected(&u.source.key) && !protected(&u.key));
    state.upload_intents.retain(|u| !protected(&u.source.key));
    state
        .pending_apple_trash
        .retain(|o| !o.assets.iter().any(|a| protected(&a.key)));
    state
        .pending_trash
        .retain(|o| !o.assets.iter().any(|a| protected(&a.key)));
    state
        .apple_visibility_operations
        .retain(|o| !o.targets.iter().any(|t| protected(&t.key)));
    state
        .pending_edit_pastes
        .retain(|p| !protected(&p.key) && !p.before.assets.iter().any(|a| protected(&a.key)));
    if state
        .edit_clipboard
        .as_ref()
        .and_then(|c| c.source_key.as_ref())
        .is_some_and(protected)
    {
        state.edit_clipboard = None;
    }
    if let Some(trash) = &mut state.trash {
        trash
            .items
            .retain(|item| !protected(&item.asset.key) && !protected(&item.identity.key));
    }
}

#[cfg(any(test, feature = "test-support"))]
impl PublishedLibrary {
    pub(crate) fn from_canonical(canonical: &Rows) -> Self {
        let access = ContentAccess::new(canonical);
        let mut state = canonical.clone();
        omit_protected_records(&mut state, &access);
        state
            .snapshots
            .iter_mut()
            .for_each(|s| s.assets.retain(|a| access.visible(&a.key)));
        for r in &mut state.receipts {
            // Aggregate signatures cannot be attributed safely to the visible
            // members of a mixed receipt. Keep its identity and workflow phase.
            if !access.receipt_visible(r) {
                r.signatures.clear();
            }
            for a in r.source.iter_mut().chain(&mut r.destination) {
                redact_asset(&access, a);
            }
        }
        redact_amazon_uploads(canonical, &access, &mut state.amazon_uploads);
        for o in &mut state.pending_apple_trash {
            for a in &mut o.assets {
                redact_asset(&access, a);
            }
        }
        for u in &mut state.pending_uploads {
            if !access.visible(&u.source.key) {
                redact_upload_evidence(&mut u.resource, &mut u.signature);
            }
            redact_asset(&access, &mut u.source);
        }
        for u in &mut state.upload_intents {
            if !access.visible(&u.source.key) {
                redact_upload_evidence(&mut u.resource, &mut u.signature);
            }
            redact_asset(&access, &mut u.source);
        }
        for p in &mut state.pending_edit_pastes {
            if !access.visible(&p.key) {
                p.name = "非公開の写真".into();
                p.before.files.clear();
                p.initial_adjustment = None;
                for a in &mut p.before.assets {
                    redact_asset(&access, a);
                }
            }
        }
        publish_album_members(&mut state, &access);
        if let Some(c) = &mut state.edit_clipboard
            && c.source_key.as_ref().is_none_or(|k| !access.visible(k))
        {
            c.source_name = "非公開の写真".into();
        }
        Self {
            apple_visibility_operations: state
                .apple_visibility_operations
                .iter()
                .map(|operation| operation.summary_with_history(&state.apple_visibility_operations))
                .collect(),
            edit_clipboard: state.edit_clipboard,
            pending_edit_pastes: state.pending_edit_pastes,
            schema_version: state.schema_version,
            apple_scope: state.apple_scope,
            connection: state.connection,
            amazon_connection: state.amazon_connection,
            amazon_connections: state.amazon_connections,
            immich_connections: state.immich_connections,
            connection_names: state.connection_names,
            amazon_uploads: state.amazon_uploads,
            snapshots: state.snapshots,
            receipts: state.receipts,
            albums: state.albums,
            pending_uploads: state.pending_uploads,
            upload_intents: state.upload_intents,
            trash: state.trash,
            pending_trash: state.pending_trash,
            pending_apple_trash: state.pending_apple_trash,
        }
    }
}

/// Canonical album membership includes private resources for fresh write
/// verification. Public membership grants no authority beyond the ordinary
/// catalog, including for another owner's shared album or an unavailable scan.
#[cfg(any(test, feature = "test-support"))]
fn publish_album_members(state: &mut Rows, access: &ContentAccess) {
    let ordinary: BTreeSet<_> = state
        .snapshots
        .iter()
        .filter(|s| s.access != ScanAccess::Unavailable)
        .flat_map(|s| {
            s.assets.iter().filter_map(|a| {
                (a.key.provider == s.provider && a.key.scope == s.scope && access.visible(&a.key))
                    .then_some(a.key.clone())
            })
        })
        .collect();
    for snapshot in &mut state.albums {
        for album in &mut snapshot.albums {
            album.members.retain(|key| {
                snapshot.access != ScanAccess::Unavailable
                    && key.provider == snapshot.provider
                    && key.scope == snapshot.scope
                    && ordinary.contains(key)
                    && access.visible(key)
            });
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
fn redact_amazon_uploads(
    canonical: &Rows,
    access: &ContentAccess,
    uploads: &mut [crate::amazon::UploadRecord],
) {
    for upload in uploads {
        let visible = canonical
            .receipts
            .iter()
            .find(|r| r.id == upload.receipt_id)
            .is_some_and(|r| {
                r.source
                    .iter()
                    .chain(&r.destination)
                    .all(|a| access.visible(&a.key))
            });
        if !visible {
            upload.name = "非公開の写真".into();
            upload.md5.clear();
            upload.signature.sha256.clear();
            upload.signature.bytes = 0;
            upload.node_id = None;
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
fn redact_upload_evidence(resource: &mut PhotoResource, signature: &mut FileSignature) {
    resource.id.clear();
    resource.name = "非公開の写真".into();
    resource.role = ResourceRole::Image;
    resource.sha1 = None;
    resource.bytes = None;
    // This deliberately invalid placeholder belongs only to PublishedLibrary;
    // all reconciliation and mutation authorization use the canonical proof.
    signature.sha256.clear();
    signature.bytes = 0;
}

#[cfg(any(test, feature = "test-support"))]
fn redact_asset(access: &ContentAccess, asset: &mut StoredAsset) {
    if access.visible(&asset.key) {
        return;
    }
    asset.apple_visibility = if access.hidden.contains(&asset.key) {
        crate::domain::AppleVisibility::Hidden
    } else {
        crate::domain::AppleVisibility::Unknown
    };
    redact_details(asset);
}

pub(crate) fn redact_details(asset: &mut StoredAsset) {
    asset.name = "非公開の写真".into();
    asset.revision.clear();
    asset.immich_parent_revision = None;
    asset.resources.clear();
    asset.captured_at = None;
    asset.modified_at = None;
    asset.latitude = None;
    asset.longitude = None;
    asset.is_favorite = false;
    asset.inventory_complete = false;
    asset.deletion_blockers = vec!["可視性を確認できない写真です。".into()];
}

#[cfg(test)]
mod amazon_upload_tests {
    use super::*;
    use crate::domain::{AppleVisibility, TransferIntent, TransferPhase};

    fn apple(id: &str, visibility: AppleVisibility) -> Result<StoredAsset, String> {
        let mut connection = crate::amazon::Connection::provisional("credential")?;
        connection.owner_id = "owner".into();
        connection.scope = "amazon.co.jp|owner".into();
        let node: crate::amazon::Node = serde_json::from_value(serde_json::json!({
            "id":"photo","name":"photo.jpg","ownerId":"owner",
            "modifiedDate":"2026-10-23T00:00:00Z","status":"AVAILABLE",
            "contentProperties":{"size":3,"md5":"900150983cd24fb0d6963f7d28e17f72"}
        }))
        .map_err(|e| e.to_string())?;
        let mut asset = node.record(&connection);
        asset.key = AssetKey {
            provider: Provider::Apple,
            scope: "apple".into(),
            asset_id: id.into(),
        };
        asset.apple_visibility = visibility;
        Ok(asset)
    }
    fn receipt(id: &str, source: StoredAsset) -> TransferReceipt {
        TransferReceipt {
            id: id.into(),
            created_at: 1.0,
            phase: TransferPhase::Copying,
            intent: TransferIntent::Copy,
            source: vec![source],
            destination: vec![],
            destination_provider: Provider::Amazon,
            destination_scope: "amazon.co.jp|owner".into(),
            signatures: BTreeSet::new(),
        }
    }
    fn upload(receipt_id: &str) -> crate::amazon::UploadRecord {
        crate::amazon::UploadRecord {
            receipt_id: receipt_id.into(),
            scope: "amazon.co.jp|owner".into(),
            name: "photo.jpg".into(),
            signature: FileSignature {
                sha256: "b".repeat(64),
                bytes: 3,
            },
            md5: "900150983cd24fb0d6963f7d28e17f72".into(),
            node_id: Some("photo".into()),
            verified: false,
        }
    }

    #[test]
    fn protected_upload_records_are_omitted_and_hidden_ones_redacted() -> Result<(), String> {
        let protected = apple("protected", AppleVisibility::Visible)?;
        let hidden = apple("hidden", AppleVisibility::Hidden)?;
        let canonical = Rows {
            schema_version: crate::immich_live_writes::CURRENT_SCHEMA_VERSION,
            apple_scope: "apple".into(),
            snapshots: vec![LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                assets: vec![protected.clone(), hidden.clone()],
                access: ScanAccess::Full,
                scanned_at: Some(1.0),
            }],
            protected_entries: vec![crate::protection::PersistentProtectedEntry {
                id: "entry".into(),
                key: protected.key.clone(),
            }],
            receipts: vec![
                receipt("protected-receipt", protected),
                receipt("hidden-receipt", hidden),
            ],
            amazon_uploads: vec![upload("protected-receipt"), upload("hidden-receipt")],
            ..Rows::default()
        };
        let before = canonical.amazon_uploads.clone();
        let published = PublishedLibrary::from_canonical(&canonical);
        assert!(
            published
                .receipts
                .iter()
                .all(|r| r.id != "protected-receipt")
        );
        let [record] = published.amazon_uploads.as_slice() else {
            return Err("expected only the nonprotected upload record".into());
        };
        assert_eq!(record.receipt_id, "hidden-receipt");
        assert_eq!(record.name, "非公開の写真");
        assert!(record.md5.is_empty() && record.node_id.is_none());
        // The private canonical journal, including the protected fence, is untouched.
        assert_eq!(canonical.amazon_uploads, before);
        Ok(())
    }
}
