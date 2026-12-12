//! Row interchange for the offline v6 store and catalog fixtures.
use crate::{
    app::ConnectionSettings,
    domain::{LibrarySnapshot, TransferReceipt},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rows {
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

pub fn migrate(mut raw: Value) -> Result<Rows, String> {
    let version = raw["schemaVersion"]
        .as_u64()
        .ok_or("カタログ形式が不正です。既存ファイルは変更しません。")?;
    if !(1..=u64::from(crate::immich_live_writes::CURRENT_SCHEMA_VERSION)).contains(&version) {
        return Err("未対応のカタログ形式です。既存ファイルは変更しません。".into());
    }
    crate::metadata::migrate_journal(&mut raw, version)?;
    if version < 11 {
        if raw
            .get("externalImports")
            .is_some_and(|value| !value.is_null())
        {
            return Err(
                "旧形式に未対応の取り込み記録があります。既存ファイルは変更しません。".into(),
            );
        }
        raw["externalImports"] = serde_json::json!([]);
    } else if !raw.get("externalImports").is_some_and(Value::is_array) {
        return Err("取り込み記録の構成が不正です。既存ファイルは変更しません。".into());
    }
    let live_fields = ["immichLiveOperations", "immichLiveUnstartedClosures"];
    let live_since = u64::from(crate::immich_live_writes::LIVE_JOURNAL_SCHEMA_VERSION);
    if version < live_since
        && live_fields
            .iter()
            .any(|field| raw.get(field).is_some_and(|v| !v.is_null()))
    {
        return Err(
            "旧形式に未対応の Live 変更記録があります。既存ファイルは変更しません。".into(),
        );
    }
    for field in live_fields {
        if version < live_since {
            raw[field] = serde_json::json!([]);
        } else if !raw.get(field).is_some_and(Value::is_array) {
            return Err("Live 変更記録の構成が不正です。既存ファイルは変更しません。".into());
        }
    }
    if version == 1 {
        convert_dates(&mut raw);
        raw["schemaVersion"] = Value::from(2);
        if let Some(receipts) = raw["receipts"].as_array_mut() {
            for r in receipts {
                r["intent"] = Value::from("copy");
            }
        }
    }
    if version < 7
        && raw["immichVisibilityOperations"]
            .as_array()
            .is_some_and(|ops| {
                ops.iter()
                    .any(|o| o.get("kind").is_some_and(|k| k != "lockedTransition"))
            })
    {
        return Err("旧形式に未対応の操作があります。既存ファイルは変更しません。".into());
    }
    if version < 8
        && raw["immichVisibilityOperations"]
            .as_array()
            .is_some_and(|ops| {
                ops.iter().any(|op| {
                    op.get("selectedObservation")
                        .is_some_and(|value| !value.is_null())
                })
            })
    {
        return Err("旧形式に未対応の観測があります。既存ファイルは変更しません。".into());
    }
    if version < 12 {
        migrate_connection_roster(&mut raw);
    }
    raw["schemaVersion"] = Value::from(crate::immich_live_writes::CURRENT_SCHEMA_VERSION);
    let state: Rows = serde_json::from_value(raw)
        .map_err(|_| "カタログを読み出せません。既存ファイルは変更しません。".to_owned())?;
    let mut ids = BTreeSet::new();
    for op in &state.apple_visibility_operations {
        crate::apple_visibility::validate_operation(op, &state.apple_scope)?;
        if !ids.insert(&op.id) {
            return Err("非表示の操作 UUID が重複しています。".into());
        }
    }
    for operation in &state.immich_visibility_operations {
        crate::immich_visibility::validate_operation(operation)?;
        if !ids.insert(&operation.id) {
            return Err("非表示の操作 UUID が重複しています。".into());
        }
    }
    crate::protection::validate_membership(&state)?;
    crate::immich_live_writes::validate_library(&state)?;
    crate::connections::validate(&state)?;
    Ok(state)
}

/// The old Immich settings carry no account identity, so the user reconnects.
/// Catalogs stay; unregistered scopes are forgotten on the next refresh.
fn migrate_connection_roster(raw: &mut Value) {
    raw["connection"] = Value::Null;
    raw["immichConnections"] = serde_json::json!([]);
    raw["connectionNames"] = serde_json::json!([]);
    raw["amazonConnections"] = match raw.get("amazonConnection") {
        Some(connection) if !connection.is_null() => serde_json::json!([connection]),
        _ => serde_json::json!([]),
    };
}
fn convert_dates(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if ["createdAt", "capturedAt", "modifiedAt", "scannedAt"].contains(&key.as_str()) {
                    if let Some(old) = value.as_f64() {
                        *value = Value::from(old + 978_307_200.0);
                    }
                } else {
                    convert_dates(value);
                }
            }
        }
        Value::Array(array) => {
            for v in array {
                convert_dates(v);
            }
        }
        _ => {}
    }
}
