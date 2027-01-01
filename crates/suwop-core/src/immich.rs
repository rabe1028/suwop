mod embedded;
pub(crate) mod facts;
mod full_sync;
mod keywords;
mod metadata_edit;
mod search;
pub mod stack;
use crate::{
    app::{Context, ShellOperation, io},
    domain::{AssetKey, PhotoResource, Provider, ResourceRole, StoredAsset, normalize_sha1},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use url::Url;
pub mod albums;
mod uploads;
pub use uploads::{
    PendingUpload, UploadForgetPrompt, UploadMetadataPlan, UploadPhase, UploadResumePrompt,
};
mod current_image;
pub use current_image::RemoteCurrentImageInput;
mod trash;
mod upload_intents;
pub use upload_intents::{UploadIntent, UploadIntentForgetPrompt};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}
impl Version {
    #[must_use]
    pub fn uses_cursor(&self) -> bool {
        self.major == 3 && self.minor >= 2
    }
    #[must_use]
    pub fn uses_edited_previews(&self) -> bool {
        self.major == 3 || self.major == 2 && self.minor >= 6
    }
    #[must_use]
    pub fn description(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }
}
use crate::transport::Access;
pub use crate::transport::{
    HttpRequest, HttpResponse, OrdinaryContentAuthorization, OrdinaryContentPurpose,
    OrdinarySessionGuard, UploadPart,
};

/// Immich routes that only observe state, including its POST searches.
/// Every other route may change the library.
#[must_use]
pub fn access(path: &str, method: &str) -> Access {
    let route = path.split('?').next().unwrap_or(path);
    match method {
        "GET" => Access::Read,
        "POST"
            if matches!(
                route,
                "search/metadata" | "sync/full-sync" | "assets/bulk-upload-check"
            ) =>
        {
            Access::Read
        }
        _ => Access::Mutation,
    }
}

#[derive(Clone)]
pub struct Session {
    pub ordinary_content_guard: Option<OrdinarySessionGuard>,
    pub ordinary_content_context: Option<OrdinaryContentAuthorization>,
    pub endpoint: String,
    pub key: String,
    pub user_id: String,
    pub scope: String,
    pub version: Version,
}
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("key", &"[redacted]")
            .field("user_id", &self.user_id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}
pub fn endpoint(address: &str, allow_http: bool) -> Result<String, String> {
    // Check segments before Url normalizes away dot segments.
    if address.split('/').any(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "." | ".." | "%2e" | "%2e%2e" | ".%2e" | "%2e."
        )
    }) {
        return Err("接続先のパスが不正です。".into());
    }
    let mut url = Url::parse(address.trim()).map_err(|_| "URL が不正です。")?;
    if !(url.scheme() == "https" || url.scheme() == "http" && allow_http)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("有効な HTTPS URL を入力してください。HTTP は明示的な許可が必要です。".into());
    }
    let mut path = url.path().trim_end_matches('/').to_owned();
    if !path.ends_with("/api") {
        path.push_str("/api");
    }
    url.set_path(&path);
    Ok(url.to_string())
}
#[must_use]
pub fn same_origin(a: &str, b: &str) -> bool {
    match (Url::parse(a), Url::parse(b)) {
        (Ok(a), Ok(b)) => {
            a.scheme() == b.scheme()
                && a.host_str() == b.host_str()
                && a.port_or_known_default() == b.port_or_known_default()
        }
        _ => false,
    }
}
pub fn valid_id(id: &str) -> Result<(), String> {
    let parts: Vec<_> = id.split('-').collect();
    if parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        Ok(())
    } else {
        Err("Immich ID が不正です。".into())
    }
}
#[derive(Debug)]
pub struct ListingPages {
    now: f64,
    view: Option<&'static str>,
    pages: search::SearchPages,
    sync: full_sync::FullSync,
    facts: facts::ListedFacts,
}
impl ListingPages {
    #[must_use]
    pub fn new(now: f64) -> Self {
        Self {
            now,
            view: Some("timeline"),
            pages: search::SearchPages::default(),
            sync: full_sync::FullSync::Initial,
            facts: facts::ListedFacts::default(),
        }
    }

    /// What the last page said about its assets, by their IDs.
    pub(crate) fn take_facts(&mut self) -> facts::ListedFacts {
        std::mem::take(&mut self.facts)
    }
}

impl Session {
    pub fn from_credentials(
        address: &str,
        key: &str,
        allow_http: bool,
        version: Version,
    ) -> Result<Self, String> {
        if key.is_empty() || key.contains(['\r', '\n']) {
            return Err("API キーが不正です。".into());
        }
        Ok(Self {
            ordinary_content_guard: None,
            ordinary_content_context: None,
            endpoint: endpoint(address, allow_http)?,
            key: key.into(),
            user_id: String::new(),
            scope: String::new(),
            version,
        })
    }

    /// For an exact import result or durable upload record only. Preserve
    /// the generation fence even before the next catalog listing.
    pub(crate) fn destination_readback(&self, keys: &[AssetKey]) -> Result<Self, String> {
        if keys.is_empty()
            || keys.iter().any(|key| {
                key.provider != Provider::Immich
                    || key.scope != self.scope
                    || valid_id(&key.asset_id).is_err()
            })
        {
            return Err("転送先の原本を特定できません。".into());
        }
        self.check_content_guard()?;
        let mut session = self.clone();
        if let Some(context) = &mut session.ordinary_content_context {
            context.source_keys = keys.to_vec();
            context.purpose = OrdinaryContentPurpose::DestinationReadback;
        }
        Ok(session)
    }

    pub(crate) fn check_content_guard(&self) -> Result<(), String> {
        if self
            .ordinary_content_guard
            .as_ref()
            .is_some_and(|g| !g.current())
        {
            return Err("写真へのアクセスが変わりました。処理を中止しました。".into());
        }
        Ok(())
    }
    fn content_authorization(&self, path: &str) -> Option<OrdinaryContentAuthorization> {
        let context = self.ordinary_content_context.as_ref()?;
        let asset_id = path
            .strip_prefix("assets/")
            .and_then(|tail| tail.split(['/', '?']).next());
        let id = asset_id.filter(|id| valid_id(id).is_ok())?;
        let mut result = context.clone();
        if result.source_keys.is_empty() {
            result.source_keys.push(AssetKey {
                provider: Provider::Immich,
                scope: self.scope.clone(),
                asset_id: id.into(),
            });
        }
        Some(result)
    }
    pub fn preview_request(&self, id: &str, preview: bool) -> Result<HttpRequest, String> {
        valid_id(id)?;
        let size = if preview { "preview" } else { "thumbnail" };
        let edited = if self.version.uses_edited_previews() {
            "&edited=true"
        } else {
            ""
        };
        Ok(self.request(
            &format!("assets/{id}/thumbnail?size={size}{edited}"),
            "GET",
            None,
        ))
    }

    #[must_use]
    pub fn request(&self, path: &str, method: &str, body: Option<Value>) -> HttpRequest {
        HttpRequest {
            immich_archive_authorization: None,
            immich_visibility_authorization: None,
            ordinary_content_authorization: (access(path, method) == Access::Read)
                .then(|| self.content_authorization(path))
                .flatten(),
            url: format!("{}/{path}", self.endpoint),
            method: method.into(),
            headers: BTreeMap::from([
                ("x-api-key".into(), self.key.clone()),
                ("Accept".into(), "application/json".into()),
            ]),
            body,
            fields: BTreeMap::new(),
            files: Vec::new(),
            download_path: None,
            download_byte_limit: None,
            json_text_response: None,
        }
    }
    pub async fn json<T: serde::de::DeserializeOwned>(
        &self,
        ctx: &Context,
        path: &str,
        method: &str,
        body: Option<Value>,
    ) -> Result<T, String> {
        self.check_content_guard()?;
        let response: HttpResponse =
            io(ctx, ShellOperation::Http(self.request(path, method, body))).await?;
        // A read across an access change is never used. A write cannot be
        // recalled, so its answer is still interpreted.
        if access(path, method) == Access::Read {
            self.check_content_guard()?;
        }
        check_status(response.status)?;
        serde_json::from_value(response.body)
            .map_err(|_| "Immich の応答形式が不正です。".to_owned())
    }
    pub async fn asset(&self, ctx: &Context, id: &str) -> Result<Asset, String> {
        let a = self.owned_asset(ctx, id).await?;
        if a.is_trashed || a.visibility.as_deref() == Some("locked") {
            return Err("写真の所有者または状態が変わりました。".into());
        }
        Ok(a)
    }
    pub async fn files(&self, ctx: &Context, id: &str) -> Result<Vec<AssetFile>, String> {
        valid_id(id)?;
        self.json(ctx, &format!("asset-files?assetId={id}"), "GET", None)
            .await
    }
    pub async fn favorite(&self, ctx: &Context, id: &str, value: bool) -> Result<Asset, String> {
        // Validate ownership before changing an asset, then confirm the saved value.
        self.asset(ctx, id).await?;
        let _: Value = self
            .json(
                ctx,
                &format!("assets/{id}"),
                "PUT",
                Some(json!({"isFavorite":value})),
            )
            .await?;
        let current = self.asset(ctx, id).await?;
        if current.is_favorite != value {
            return Err("お気に入りの保存結果を確認できません。一覧を更新してください。".into());
        }
        Ok(current)
    }
    pub async fn metadata(
        &self,
        ctx: &Context,
        ids: &[String],
        change: &crate::metadata::MetadataChange,
    ) -> Result<Vec<Asset>, String> {
        // Confirm every selected ID and owner before the single bulk write.
        if ids.is_empty() {
            return Err("変更する写真を選択してください。".into());
        }
        for id in ids {
            self.asset(ctx, id).await?;
        }
        let mut body = change.immich_fields()?;
        body["ids"] = json!(ids);
        let _: Value = self.json(ctx, "assets", "PUT", Some(body)).await?;
        let mut fresh = Vec::new();
        for id in ids {
            let asset = self.asset(ctx, id).await?;
            if change.action == crate::metadata::MetadataAction::SetCapturedAt {
                // Extraction can finish before this immediate read and derive a
                // GPS display zone. Validate the requested instant, not its label.
                let instant = asset.record(&self.scope, None, None).captured_at;
                let zone = asset
                    .exif_info
                    .as_ref()
                    .and_then(|exif| exif.time_zone.as_deref());
                if !instant
                    .zip(change.captured_at)
                    .is_some_and(|(actual, expected)| {
                        crate::domain::same_capture_date(actual, expected)
                    })
                    || !zone.is_some_and(crate::metadata::fixed_zone::valid)
                {
                    return Err("日時の保存結果を確認できません。".into());
                }
            }
            fresh.push(asset);
        }
        Ok(fresh)
    }
    /// Metadata-only refinement for a freshly enumerated exact owned asset.
    /// Search omits stack knowledge even when it includes stacked members, and it omits tags.
    /// Returns the keywords of the same revision.
    pub(crate) async fn read_details(
        &self,
        ctx: &Context,
        asset: &mut Asset,
    ) -> Option<Vec<String>> {
        if asset.stack == crate::domain::ImmichStackState::Unstacked
            || asset.stack.membership.is_some()
            || asset.owner_id != self.user_id
            || asset.is_trashed
            || asset.visibility.as_deref() == Some("locked")
            || valid_id(&asset.id).is_err()
            || self.check_content_guard().is_err()
        {
            return None;
        }
        let mut request = self.request(&format!("assets/{}", asset.id), "GET", None);
        // This exact metadata request may precede publication of a new catalog key.
        // It cannot be reused for original/thumbnail reads or arbitrary paths.
        request.ordinary_content_authorization = None;
        let response: Result<HttpResponse, _> = io(ctx, ShellOperation::Http(request)).await;
        self.check_content_guard().ok()?;
        let response = response.ok()?;
        check_status(response.status).ok()?;
        let keywords = facts::keywords(&response.body);
        let fresh: Asset = serde_json::from_value(response.body).ok()?;
        asset.adopt_stack(&fresh).then_some(keywords).flatten()
    }
    pub async fn listing_page(
        &self,
        ctx: &Context,
        listing: &mut ListingPages,
    ) -> Result<Option<Vec<Asset>>, String> {
        if self.version.major == 2 && self.version.minor == 7 {
            let page = self.full_sync_page(ctx, listing).await?;
            if !matches!(listing.sync, full_sync::FullSync::Search) {
                return Ok(page);
            }
        }
        let Some(view) = listing.view else {
            return Ok(None);
        };
        let now = date_string(listing.now);
        let body = if self.version.uses_cursor() {
            json!({"filter":{"visibility":{"in":["timeline","archive"]},"trashedAt":{"eq":null},"createdAt":{"lte":now}},"orderBy":{"field":"fileCreatedAt","direction":"desc"},"withPeople":true})
        } else {
            json!({"visibility":view,"createdBefore":now,"withPeople":true})
        };
        let (rows, more) = listing.pages.fetch(self, ctx, body).await?;
        facts::collect(&rows, &mut listing.facts);
        let mut items = search::decode(rows)?;
        if !more {
            listing.view = (view == "timeline" && !self.version.uses_cursor()).then_some("archive");
            listing.pages = search::SearchPages::default();
        }
        items.retain(|a| {
            a.owner_id == self.user_id && !a.is_trashed && a.visibility.as_deref() != Some("locked")
        });
        Ok(Some(items))
    }
    pub async fn download(
        &self,
        ctx: &Context,
        id: &str,
        path: &str,
        expected_bytes: Option<u64>,
    ) -> Result<(), String> {
        valid_id(id)?;
        self.check_content_guard()?;
        let request = self
            .request(&format!("assets/{id}/original?edited=false"), "GET", None)
            .with_download(path, expected_bytes);
        let response: HttpResponse = io(ctx, ShellOperation::Http(request)).await?;
        self.check_content_guard()?;
        check_status(response.status)
    }
    pub async fn trash(&self, ctx: &Context, ids: &[String]) -> Result<(), String> {
        self.submit_trash(ctx, ids, false).await
    }

    /// Explicit Move only: the native shell retains the original workflow
    /// context and gates the actual network submission against revocation.
    pub(crate) async fn trash_move(&self, ctx: &Context, ids: &[String]) -> Result<(), String> {
        self.submit_trash(ctx, ids, true).await
    }

    async fn submit_trash(
        &self,
        ctx: &Context,
        ids: &[String],
        native_gate: bool,
    ) -> Result<(), String> {
        if ids.is_empty() {
            return Err("削除対象がありません。".into());
        }
        for id in ids {
            valid_id(id)?;
        }
        self.check_content_guard()?;
        let request = self.request("assets", "DELETE", Some(json!({"ids":ids,"force":false})));
        let operation = if native_gate {
            ShellOperation::HttpDeletion(request)
        } else {
            ShellOperation::Http(request)
        };
        let response: HttpResponse = io(ctx, operation).await?;
        check_status(response.status)
    }
}
pub async fn connect(
    ctx: &Context,
    address: &str,
    key: &str,
    allow_http: bool,
) -> Result<Session, String> {
    let mut session = Session::from_credentials(
        address,
        key,
        allow_http,
        Version {
            major: 0,
            minor: 0,
            patch: 0,
        },
    )?;
    session.version = session.json(ctx, "server/version", "GET", None).await?;
    if ![2, 3].contains(&session.version.major) {
        return Err("未対応の Immich メジャーバージョンです。".into());
    }
    let user: Value = session.json(ctx, "users/me", "GET", None).await?;
    session.user_id = user["id"]
        .as_str()
        .ok_or("利用者を確認できません。")?
        .into();
    valid_id(&session.user_id)?;
    session.scope = format!("{}#{}", session.endpoint, session.user_id);
    Ok(session)
}
pub fn check_status(status: u16) -> Result<(), String> {
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!(
            "Immich が HTTP {status} を返しました。URL・権限・接続を確認してください。"
        ))
    }
}
#[must_use]
// Chrono takes integer seconds/nanoseconds; the fractional part is bounded by floor.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn date_string(seconds: f64) -> String {
    if !seconds.is_finite() {
        return String::new();
    }
    let whole = seconds.floor();
    let nanos = ((seconds - whole) * 1_000_000_000.0).round() as u32;
    let (whole, nanos) = if nanos == 1_000_000_000 {
        (whole + 1.0, 0)
    } else {
        (whole, nanos)
    };
    chrono::DateTime::from_timestamp(whole as i64, nanos).map_or_else(String::new, |d| {
        d.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
    })
}
fn upload_date(seconds: f64) -> Result<String, String> {
    if !seconds.is_finite() || !(-62_135_596_800.0..253_402_300_800.0).contains(&seconds) {
        return Err("転送元の日時を確認できません。アップロードを開始していません。".into());
    }
    Ok(date_string(seconds))
}
pub(crate) fn parse_date(value: &str) -> Option<f64> {
    chrono::DateTime::parse_from_rfc3339(value).ok().map(|d| {
        #[allow(clippy::cast_precision_loss)]
        {
            d.timestamp() as f64 + f64::from(d.timestamp_subsec_nanos()) / 1_000_000_000.0
        }
    })
}
#[must_use]
pub fn safe_name(name: &str) -> String {
    let base = name
        .rsplit('/')
        .next()
        .unwrap_or("original")
        .replace(['\\', '"', '\r', '\n'], "_");
    if base.is_empty() {
        "original".into()
    } else {
        base
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    #[serde(default, skip_serializing_if = "stack::StackInventory::is_unknown")]
    pub stack: stack::StackInventory,
    pub id: String,
    pub owner_id: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub original_file_name: String,
    pub checksum: String,
    pub file_created_at: String,
    pub file_modified_at: String,
    pub updated_at: String,
    pub is_favorite: bool,
    pub is_offline: bool,
    pub is_trashed: bool,
    pub visibility: Option<String>,
    pub is_edited: Option<bool>,
    pub is_external: Option<bool>,
    #[serde(default, deserialize_with = "nullable_library")]
    pub library_id: LibraryStorage,
    pub live_photo_video_id: Option<String>,
    pub exif_info: Option<Exif>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Exif {
    pub file_size_in_byte: Option<u64>,
    pub date_time_original: Option<String>,
    pub time_zone: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetFile {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub path: String,
}

impl Asset {
    pub(crate) fn adopt_stack(&mut self, fresh: &Self) -> bool {
        let same = self.id == fresh.id
            && self.owner_id == fresh.owner_id
            && self.checksum == fresh.checksum
            && self.updated_at == fresh.updated_at
            && self.visibility == fresh.visibility
            && !fresh.is_trashed;
        if same {
            self.stack = fresh.stack.clone();
        }
        same
    }

    #[must_use]
    pub fn record(
        &self,
        scope: &str,
        companion: Option<&Self>,
        files: Option<&[AssetFile]>,
    ) -> StoredAsset {
        let ext = self
            .original_file_name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let raw = [
            "dng", "rw2", "raw", "arw", "cr2", "cr3", "nef", "nrw", "raf", "orf", "pef", "srw",
            "rwl", "3fr", "iiq",
        ];
        let role = if self.media_type == "VIDEO" {
            ResourceRole::Video
        } else if raw.contains(&ext.as_str()) {
            ResourceRole::RawImage
        } else {
            ResourceRole::Image
        };
        let mut resources = vec![PhotoResource {
            id: self.id.clone(),
            name: self.original_file_name.clone(),
            role,
            sha1: normalize_sha1(Some(&self.checksum)),
            bytes: self.exif_info.as_ref().and_then(|e| e.file_size_in_byte),
        }];
        let mut blockers = Vec::new();
        let external = self.is_external.or(match self.library_id {
            LibraryStorage::Unknown => None,
            LibraryStorage::Internal => Some(false),
            LibraryStorage::External => Some(true),
        });
        for (blocked, text) in [
            (
                external != Some(false),
                "External Library または保存種別未確認",
            ),
            (
                self.is_edited != Some(false),
                "編集あり、または編集状態未確認",
            ),
            (
                self.is_offline || self.is_trashed,
                "オフラインまたはゴミ箱内",
            ),
            (
                !["IMAGE", "VIDEO"].contains(&self.media_type.as_str()),
                "未対応のメディア形式",
            ),
        ] {
            if blocked {
                blockers.push(text.into());
            }
        }
        if let Some(video) = &self.live_photo_video_id {
            resources.push(Self::live_resource(video, companion));
            blockers.push("Live Photo は関連情報保護のためコピーのみ".into());
        }
        inventory_sidecars(files, &mut resources, &mut blockers);
        StoredAsset {
            immich_parent_revision: Some(self.revision(None)),
            immich_visibility: match self.visibility.as_deref() {
                Some("timeline") => Some(crate::immich_visibility::ImmichVisibility::Timeline),
                Some("archive") => Some(crate::immich_visibility::ImmichVisibility::Archive),
                Some("locked") => Some(crate::immich_visibility::ImmichVisibility::Locked),
                _ => None,
            },
            immich_stack: self.stack.state.clone(),
            immich_stack_membership: self.stack.membership.clone(),
            apple_visibility: crate::domain::AppleVisibility::Visible,
            key: AssetKey {
                provider: Provider::Immich,
                scope: scope.into(),
                asset_id: self.id.clone(),
            },
            name: self.original_file_name.clone(),
            captured_at: self.capture_date(),
            modified_at: parse_date(&self.file_modified_at),
            revision: self.revision(companion),
            resources,
            is_favorite: self.is_favorite,
            latitude: self.exif_info.as_ref().and_then(|e| e.latitude),
            longitude: self.exif_info.as_ref().and_then(|e| e.longitude),
            inventory_complete: self.live_photo_video_id.is_none()
                || companion.is_some_and(|c| {
                    Some(&c.id) == self.live_photo_video_id.as_ref()
                        && c.owner_id == self.owner_id
                        && !c.is_trashed
                }),
            is_offline: self.is_offline || companion.is_some_and(|c| c.is_offline),
            deletion_blockers: blockers,
        }
    }
    fn live_resource(video: &str, companion: Option<&Self>) -> PhotoResource {
        PhotoResource {
            id: video.into(),
            name: companion
                .map_or("Live Photo 動画", |c| &c.original_file_name)
                .into(),
            role: ResourceRole::LiveVideo,
            sha1: companion.and_then(|c| normalize_sha1(Some(&c.checksum))),
            bytes: companion.and_then(|c| c.exif_info.as_ref()?.file_size_in_byte),
        }
    }

    pub(crate) fn complete_live(&self, record: &mut StoredAsset, video: &Self) -> bool {
        if self.live_photo_video_id.as_ref() != Some(&video.id)
            || video.owner_id != self.owner_id
            || video.is_trashed
            || record.immich_parent_revision.as_deref() != Some(&self.revision(None))
        {
            return false;
        }
        let Some(resource) = record
            .resources
            .iter_mut()
            .find(|r| r.role == ResourceRole::LiveVideo && r.id == video.id)
        else {
            return false;
        };
        *resource = Self::live_resource(&video.id, Some(video));
        record.revision = self.revision(Some(video));
        record.inventory_complete = true;
        record.is_offline |= video.is_offline;
        true
    }

    fn capture_date(&self) -> Option<f64> {
        // Date adjustments update EXIF independently of the original file's
        // timestamp. An invalid advertised adjustment must remain unknown.
        self.exif_info
            .as_ref()
            .and_then(|e| e.date_time_original.as_deref())
            .map_or_else(|| parse_date(&self.file_created_at), parse_date)
    }
    fn revision(&self, companion: Option<&Self>) -> String {
        format!(
            "{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            self.updated_at,
            self.checksum,
            self.live_photo_video_id,
            companion.map(|c| &c.updated_at),
            self.exif_info.as_ref().and_then(|e| e.latitude),
            self.exif_info.as_ref().and_then(|e| e.longitude),
            self.exif_info
                .as_ref()
                .and_then(|e| e.date_time_original.as_ref()),
            self.exif_info.as_ref().and_then(|e| e.time_zone.as_ref())
        )
    }
}

fn inventory_sidecars(
    files: Option<&[AssetFile]>,
    resources: &mut Vec<PhotoResource>,
    blockers: &mut Vec<String>,
) {
    match files {
        None => blockers.push("XMP sidecar の有無を確認できないためコピーのみ".into()),
        Some(files) => {
            for f in files.iter().filter(|f| f.kind == "sidecar") {
                resources.push(PhotoResource {
                    id: f.id.clone(),
                    name: safe_name(&f.path),
                    role: ResourceRole::Auxiliary,
                    sha1: None,
                    bytes: None,
                });
                blockers.push("XMP sidecar があるためコピーのみ".into());
            }
        }
    }
}

/// Missing storage evidence must remain distinct from an explicit internal-library null.
#[derive(Debug, Clone, PartialEq, Copy, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub enum LibraryStorage {
    #[default]
    Unknown,
    Internal,
    External,
}

fn nullable_library<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<LibraryStorage, D::Error> {
    Option::<String>::deserialize(deserializer).map(|id| {
        if id.is_some() {
            LibraryStorage::External
        } else {
            LibraryStorage::Internal
        }
    })
}

#[cfg(test)]
mod stack_inventory_tests {
    use super::*;
    use crate::app::{Effect, Event, ShellResponse};
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };

    fn fixture() -> Result<Asset, String> {
        serde_json::from_value(json!({"id":"33333333-3333-4333-8333-333333333333","ownerId":"owner","type":"IMAGE","originalFileName":"photo.jpg","checksum":"a".repeat(40),"fileCreatedAt":"2026-01-01T00:00:00Z","fileModifiedAt":"2026-01-01T00:00:00Z","updatedAt":"revision","isFavorite":false,"isOffline":false,"isTrashed":false,"visibility":"timeline"})).map_err(|e| e.to_string())
    }
    fn session(generation: Arc<AtomicU64>) -> Session {
        Session {
            endpoint: "https://fixture.example/api".into(),
            key: "key".into(),
            user_id: "owner".into(),
            scope: "scope".into(),
            version: Version {
                major: 3,
                minor: 2,
                patch: 4,
            },
            ordinary_content_guard: Some(OrdinarySessionGuard {
                generation,
                expected: 0,
            }),
            ordinary_content_context: Some(OrdinaryContentAuthorization {
                source_keys: vec![],
                expected_revision: "revision".into(),
                purpose: OrdinaryContentPurpose::Read,
            }),
        }
    }
    #[test]
    fn metadata_refinement_is_exact_and_cannot_adopt_after_generation_change() -> Result<(), String>
    {
        for changed in [false, true] {
            let generation = Arc::new(AtomicU64::new(0));
            let session = session(generation.clone());
            let preview = session.preview_request(&fixture()?.id, false)?;
            assert!(preview.ordinary_content_authorization.is_some());
            assert!(
                session
                    .request(
                        "assets/33333333-3333-4333-8333-333333333333/original",
                        "GET",
                        None
                    )
                    .ordinary_content_authorization
                    .is_some()
            );
            let initial = fixture()?;
            let mut command = crux_core::Command::<Effect, Event>::new(move |ctx| async move {
                let mut asset = initial;
                let keywords = session.read_details(&ctx, &mut asset).await;
                ctx.send_event(Event::Finished {
                    ready: true,
                    session: None,
                    status: format!("{:?} {}", asset.stack.state, keywords.is_some()),
                    error: None,
                    preview_to_select: None,
                });
            });
            let effects = command.effects().collect::<Vec<_>>();
            assert_eq!(effects.len(), 1);
            for Effect::Io(mut effect) in effects {
                let ShellOperation::Http(request) = &effect.operation else {
                    return Err("HTTP expected".into());
                };
                assert_eq!(
                    request.url,
                    "https://fixture.example/api/assets/33333333-3333-4333-8333-333333333333"
                );
                assert_eq!(request.method, "GET");
                assert!(request.ordinary_content_authorization.is_none());
                assert!(request.download_path.is_none());
                if changed {
                    generation.fetch_add(1, Ordering::SeqCst);
                }
                let mut fresh = serde_json::to_value(fixture()?).map_err(|e| e.to_string())?;
                fresh["stack"] = Value::Null;
                fresh["tags"] = json!([]);
                effect
                    .resolve(ShellResponse {
                        value: Some(json!({"status":200,"body":fresh})),
                        error: None,
                    })
                    .map_err(|_| "resolve")?;
            }
            let events = command.events().collect::<Vec<_>>();
            let Some(Event::Finished { status, .. }) = events.last() else {
                return Err("completion".into());
            };
            let expected = if changed {
                "Unknown false"
            } else {
                "Unstacked true"
            };
            assert_eq!(status, expected);
        }
        Ok(())
    }
    #[test]
    fn refinement_never_adopts_another_identity_or_revision() -> Result<(), String> {
        for field in ["id", "ownerId", "checksum", "updatedAt", "visibility"] {
            let mut original = fixture()?;
            let mut raw = serde_json::to_value(&original).map_err(|e| e.to_string())?;
            raw[field] = json!("changed");
            raw["stack"] = Value::Null;
            let fresh = serde_json::from_value(raw).map_err(|e| e.to_string())?;
            assert!(!original.adopt_stack(&fresh));
            assert_eq!(original.stack, crate::domain::ImmichStackState::Unknown);
        }
        Ok(())
    }
}
