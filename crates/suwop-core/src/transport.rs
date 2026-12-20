//! Provider-neutral transport and ordinary-access types. They used to live in
//! `immich`, which still re-exports them, so existing paths and the generated
//! Swift wire names are unchanged.
use crate::domain::AssetKey;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const UNKNOWN_ORIGINAL_DOWNLOAD_BYTE_LIMIT: u64 = 1 << 40;

/// Whether a remote request only observes state. Each adapter classifies its
/// own routes: an HTTP method alone is not evidence, because some read-only
/// searches are POST requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Mutation,
}

#[derive(Debug, Clone)]
pub struct OrdinarySessionGuard {
    pub generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub expected: u64,
}
impl OrdinarySessionGuard {
    #[must_use]
    pub fn current(&self) -> bool {
        self.generation.load(std::sync::atomic::Ordering::SeqCst) == self.expected
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UploadPart {
    pub field: String,
    pub path: String,
    pub filename: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum OrdinaryContentPurpose {
    Read,
    DestinationReadback,
    VisibilityReconciliation,
    SelectedPresentationMetadata,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OrdinaryContentAuthorization {
    pub source_keys: Vec<AssetKey>,
    pub expected_revision: String,
    pub purpose: OrdinaryContentPurpose,
}
#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HttpRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub immich_archive_authorization: Option<crate::immich_archive::ImmichArchiveAuthorization>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub immich_visibility_authorization:
        Option<crate::immich_visibility::ImmichVisibilityAuthorization>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordinary_content_authorization: Option<OrdinaryContentAuthorization>,
    pub url: String,
    pub method: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<Value>,
    pub fields: BTreeMap<String, String>,
    pub files: Vec<UploadPart>,
    pub download_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_byte_limit: Option<u64>,
    /// For bulk pages, pass UTF-8 directly to Rust instead of constructing
    /// and round-tripping a second JSON tree in the native adapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_text_response: Option<bool>,
}
impl HttpRequest {
    pub(crate) fn with_download(mut self, path: &str, expected_bytes: Option<u64>) -> Self {
        self.download_path = Some(path.into());
        self.download_byte_limit =
            Some(expected_bytes.unwrap_or(UNKNOWN_ORIGINAL_DOWNLOAD_BYTE_LIMIT));
        self
    }
}
impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("headers", &"[redacted]")
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HttpResponse {
    pub status: u16,
    pub body: Value,
    pub path: Option<String>,
}
