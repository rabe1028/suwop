//! Immich 2.7's legacy mobile sync includes EXIF and stack membership in
//! UUID order. Metadata search omits stack even for unstacked assets.
use super::{Asset, ListingPages, Session, check_status, valid_id};
use crate::{
    app::{Context, ShellOperation, io},
    transport::HttpResponse,
};
use serde_json::{Value, json};

const LIMIT: usize = 500;
const INVALID: &str = "Immich の同期ページを確認できません。一覧は未完了です。";

#[derive(Debug, Default)]
pub(super) enum FullSync {
    #[default]
    Initial,
    After(String, usize),
    Search,
    Done,
}

impl Session {
    pub(super) async fn full_sync_page(
        &self,
        ctx: &Context,
        listing: &mut ListingPages,
    ) -> Result<Option<Vec<Asset>>, String> {
        // updatedAt can change during pagination. Filtering on it at scan
        // start would drop existing rows edited after the first request.
        // Apply the original createdAt cutoff locally instead.
        let mut body = json!({"limit":LIMIT,"updatedUntil":"9999-12-31T23:59:59.999Z"});
        let (after, page) = match &listing.sync {
            FullSync::After(id, page) => {
                body["lastId"] = json!(id);
                (Some(id.as_str()), *page)
            }
            FullSync::Initial => (None, 1),
            FullSync::Done | FullSync::Search => return Ok(None),
        };
        if page > 10_000 {
            return Err(INVALID.into());
        }
        self.check_content_guard()?;
        let mut request = self.request("sync/full-sync", "POST", Some(body));
        request.json_text_response = Some(true);
        let response: HttpResponse = io(ctx, ShellOperation::Http(request)).await?;
        self.check_content_guard()?;
        // Restricted API keys and servers without this deprecated route
        // retain normal search. Never mix two listings in a partial scan.
        if after.is_none() && matches!(response.status, 400 | 403 | 404 | 405 | 410 | 501) {
            listing.sync = FullSync::Search;
            return Ok(None);
        }
        check_status(response.status)?;
        if response.status != 200 {
            return Err(INVALID.into());
        }
        let body = match response.body {
            Value::String(text) => serde_json::from_str(&text).map_err(|_| INVALID)?,
            // Other shells can still supply a decoded JSON array.
            value => value,
        };
        if let Value::Array(rows) = &body {
            super::facts::collect(rows, &mut listing.facts);
            // This route answers with an empty list without looking for people.
            for facts in listing.facts.values_mut() {
                facts.people = None;
            }
        }
        let (items, next) = decode(body, &self.user_id, after, listing.now)?;
        let Some(id) = next else {
            listing.sync = FullSync::Done;
            return Ok(None);
        };
        listing.sync = FullSync::After(id, page + 1);
        Ok(Some(items))
    }
}

fn decode(
    body: Value,
    owner: &str,
    after: Option<&str>,
    now: f64,
) -> Result<(Vec<Asset>, Option<String>), String> {
    let Value::Array(rows) = body else {
        return Err(INVALID.into());
    };
    if rows.len() > LIMIT || !now.is_finite() {
        return Err(INVALID.into());
    }
    let cutoff =
        chrono::DateTime::parse_from_rfc3339(&super::date_string(now)).map_err(|_| INVALID)?;
    let mut cursor = after.map(str::to_owned);
    let mut items = Vec::with_capacity(rows.len());
    // A server may cap the requested limit. Only an empty raw page ends the scan.
    let more = !rows.is_empty();
    for row in rows {
        let id = row["id"].as_str().ok_or(INVALID)?;
        valid_id(id)?;
        if cursor.as_deref().is_some_and(|last| last >= id)
            || id.bytes().any(|b| b.is_ascii_uppercase())
            || row["ownerId"].as_str() != Some(owner)
        {
            return Err(INVALID.into());
        }
        cursor = Some(id.to_owned());
        // The sync endpoint can include trash and locked rows. They advance
        // the cursor but never enter staging, hydration, or the gallery.
        match row["visibility"].as_str() {
            Some("timeline" | "archive") => (),
            Some("locked" | "hidden") => continue,
            _ => return Err(INVALID.into()),
        }
        if row["isTrashed"].as_bool().ok_or(INVALID)? {
            continue;
        }
        let created =
            chrono::DateTime::parse_from_rfc3339(row["createdAt"].as_str().ok_or(INVALID)?)
                .map_err(|_| INVALID)?;
        if created > cutoff {
            continue;
        }
        items.push(serde_json::from_value(row).map_err(|_| INVALID)?);
    }
    Ok((items, if more { cursor } else { None }))
}
