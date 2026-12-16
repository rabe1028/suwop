//! Compatibility vectors for historical journal tests only.
use crate::app::CatalogFixture;

impl TryFrom<serde_json::Value> for CatalogFixture {
    type Error = String;
    /// Decode historical test vectors for the original-safety and journal
    /// compatibility tests. Production opens only the SQLite catalog.
    fn try_from(mut raw: serde_json::Value) -> Result<CatalogFixture, String> {
        use serde_json::Value;
        use std::collections::BTreeSet;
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
        let state: CatalogFixture = serde_json::from_value(raw)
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
        crate::protection::validate_entries(&state.protected_entries)?;
        crate::immich_live_writes::validate_library(&state)?;
        Ok(state)
    }
}

/// The old Immich settings carry no account identity, so the user reconnects.
/// Catalogs stay; unregistered scopes are forgotten on the next refresh.
fn migrate_connection_roster(raw: &mut serde_json::Value) {
    use serde_json::Value;
    raw["connection"] = Value::Null;
    raw["immichConnections"] = serde_json::json!([]);
    raw["connectionNames"] = serde_json::json!([]);
    raw["amazonConnections"] = match raw.get("amazonConnection") {
        Some(connection) if !connection.is_null() => serde_json::json!([connection]),
        _ => serde_json::json!([]),
    };
}
fn convert_dates(value: &mut serde_json::Value) {
    use serde_json::Value;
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
