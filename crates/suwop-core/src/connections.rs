use serde::{Deserialize, Serialize};

use crate::{app::ConnectionSettings, immich::Version};

/// Saved native credential reference bound to a verified Immich owner.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ImmichConnection {
    pub scope: String,
    pub settings: ConnectionSettings,
    pub version: Version,
}

/// User-visible name only. A name never authorizes routing to an account.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConnectionName {
    pub key: crate::browser::GalleryDestinationKey,
    pub name: String,
}

pub(crate) fn same_settings(a: &ConnectionSettings, b: &ConnectionSettings) -> bool {
    a.address == b.address && a.allow_http == b.allow_http && a.credential_id == b.credential_id
}

/// The active fields of each provider are always one roster entry.
pub(crate) fn validate(state: &crate::v6::Rows) -> Result<(), String> {
    validate_roster(&state.into())
}
pub(crate) fn validate_roster(state: &crate::workflow::roster::Roster) -> Result<(), String> {
    let mut immich = std::collections::BTreeSet::new();
    if !state
        .immich_connections
        .iter()
        .all(|c| immich.insert(&c.scope))
    {
        return Err("Immich の接続先が重複しています。".into());
    }
    let mut amazon = std::collections::BTreeSet::new();
    if !state
        .amazon_connections
        .iter()
        .all(|c| amazon.insert(&c.scope))
    {
        return Err("Amazon Photosの接続先が重複しています。".into());
    }
    if let Some(active) = &state.connection
        && state
            .immich_connections
            .iter()
            .filter(|c| same_settings(&c.settings, active))
            .count()
            != 1
    {
        return Err("Immich の選択中の接続先が保存済みの接続先と一致しません。".into());
    }
    if let Some(active) = &state.amazon_connection
        && state
            .amazon_connections
            .iter()
            .filter(|c| {
                c.scope == active.scope
                    && c.credential_id == active.credential_id
                    && c.owner_id == active.owner_id
                    && c.root_id == active.root_id
            })
            .count()
            != 1
    {
        return Err("Amazon Photosの選択中の接続先が保存済みの接続先と一致しません。".into());
    }
    validate_names(state, &immich, &amazon)
}

fn validate_names(
    state: &crate::workflow::roster::Roster,
    immich: &std::collections::BTreeSet<&String>,
    amazon: &std::collections::BTreeSet<&String>,
) -> Result<(), String> {
    let mut named = std::collections::BTreeSet::new();
    for entry in &state.connection_names {
        let registered = match entry.key.provider {
            crate::domain::Provider::Immich => immich.contains(&entry.key.scope),
            crate::domain::Provider::Amazon => amazon.contains(&entry.key.scope),
            crate::domain::Provider::Apple => false,
        };
        if !registered || !named.insert(&entry.key) {
            return Err("接続先の表示名が登録済みの接続先と一致しません。".into());
        }
    }
    Ok(())
}
