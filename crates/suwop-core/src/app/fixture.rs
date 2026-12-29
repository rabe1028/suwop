//! Test inputs for catalog seeding and offline round trips.
use crate::{
    app::ConnectionSettings,
    domain::{LibrarySnapshot, TransferReceipt},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogFixture {
    /// An intent save and its readback both failed. This is a process-local
    /// admission fence, never a journal record or data to persist/export.
    #[serde(skip)]
    pub metadata_intent_holds: Vec<crate::domain::AssetKey>,
    #[serde(default)]
    pub external_imports: Vec<crate::external_import::ImportJournal>,
    #[serde(default)]
    pub metadata_operations: Vec<crate::metadata::MetadataRecord>,
    #[serde(default)]
    pub immich_live_operations: Vec<crate::immich_live_writes::Batch>,
    #[serde(default)]
    pub immich_live_unstarted_closures: Vec<crate::immich_live_writes::UnstartedClosure>,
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
    #[serde(default)]
    pub immich_visibility_operations: Vec<crate::immich_visibility::ImmichVisibilityOperation>,
    #[serde(default)]
    pub protected_entries: Vec<crate::protection::PersistentProtectedEntry>,
    #[serde(default)]
    pub apple_visibility_operations: Vec<crate::apple_visibility::AppleVisibilityOperation>,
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

use crate::workflow::roster::Roster as Accounts;
use suwop_repository::{
    StoreError,
    settings::{ConnectionRow, Roster},
};
impl From<&CatalogFixture> for Accounts {
    fn from(s: &CatalogFixture) -> Self {
        let mut r = Self::default();
        r.apple_scope.clone_from(&s.apple_scope);
        r.connection.clone_from(&s.connection);
        r.immich_connections.clone_from(&s.immich_connections);
        r.amazon_connection.clone_from(&s.amazon_connection);
        r.amazon_connections.clone_from(&s.amazon_connections);
        r.connection_names.clone_from(&s.connection_names);
        r
    }
}
impl Roster for CatalogFixture {
    fn validate(&self) -> Result<(), StoreError> {
        Accounts::from(self).validate()
    }
    fn rows(&self) -> Result<Vec<ConnectionRow>, StoreError> {
        Accounts::from(self).rows()
    }
    fn from_rows(rows: Vec<ConnectionRow>) -> Result<Self, StoreError> {
        let r = Accounts::from_rows(rows)?;
        Ok(Self {
            connection: r.connection,
            immich_connections: r.immich_connections,
            amazon_connection: r.amazon_connection,
            amazon_connections: r.amazon_connections,
            connection_names: r.connection_names,
            ..Self::default()
        })
    }
}
