//! Legacy metadata search has no stable tie-breaker for OFFSET pagination.
//! Split by server ingestion time and publish only exhaustive responses.
//! See `formal/immich_pagination.qnt`.
use std::collections::BTreeSet;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use super::{Asset, Session};
use crate::app::Context;

const NORMAL: usize = 500;
const MAX: usize = 1000;
const INVALID: &str = "Immich の一覧のページ境界を確認できません。再度更新してください。";

#[derive(Debug, Default)]
pub(super) struct SearchPages {
    requests: u32,
    trash: bool,
    cursor: Option<String>,
    seen: BTreeSet<String>,
    pending: Vec<Window>,
}

/// Millisecond bounds [start, end). An absent end retains the original
/// createdBefore cutoff of the scan. Keep only pending bounds, no asset lists.
#[derive(Clone, Copy, Debug, Default)]
struct Window {
    start: Option<i64>,
    end: Option<i64>,
}

fn timestamp(ms: i64) -> Result<String, String> {
    Ok(DateTime::<Utc>::from_timestamp_millis(ms)
        .ok_or(INVALID)?
        .to_rfc3339_opts(SecondsFormat::Millis, true))
}

impl Window {
    fn request(self, mut body: Value) -> Result<Value, String> {
        body["page"] = json!(1);
        body["order"] = json!("desc");
        let trash = body.get("trashedBefore").is_some();
        body["withDeleted"] = json!(trash);
        if let Some(ms) = self.start {
            body["createdAfter"] = json!(timestamp(ms)?);
        }
        if let Some(ms) = self.end {
            body["createdBefore"] = json!(timestamp(ms)?);
        }
        Ok(body)
    }

    fn dates(self, items: &[Value]) -> Result<Vec<i64>, String> {
        items
            .iter()
            .map(|item| {
                let ms = item["createdAt"]
                    .as_str()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .ok_or("Immich の登録日時を確認できません。")?
                    .timestamp_millis();
                if self.start.is_some_and(|lo| ms < lo) || self.end.is_some_and(|hi| ms > hi) {
                    return Err(INVALID.into());
                }
                Ok(ms)
            })
            .collect()
    }

    fn split(self, dates: &mut [i64]) -> Option<(Self, Self)> {
        dates.sort_unstable();
        let min = *dates.first()?;
        // Only split where the sample proves both sides can contain data.
        // Never use the synthetic inclusive upper endpoint as another cut.
        let candidates = dates.partition_point(|&ms| self.end != Some(ms));
        let middle = dates.partition_point(|&ms| ms == min).max(candidates / 2);
        let &cut = dates.get(..candidates)?.get(middle)?;
        Some((
            Self {
                end: Some(cut),
                ..self
            },
            Self {
                start: Some(cut),
                ..self
            },
        ))
    }
}

impl SearchPages {
    pub(super) fn trash() -> Self {
        Self {
            trash: true,
            ..Self::default()
        }
    }

    async fn request(
        &mut self,
        session: &Session,
        ctx: &Context,
        mut body: Value,
        size: usize,
        field: &str,
    ) -> Result<(Vec<Value>, Option<String>), String> {
        self.requests += 1;
        if self.requests > 10_000 {
            return Err("ページ上限に達しました。一覧は未完了です。".into());
        }
        body["withExif"] = json!(true);
        if !self.trash {
            body["withStacked"] = json!(true);
        }
        body["size"] = json!(size);
        let mut response: Value = session
            .json(ctx, "search/metadata", "POST", Some(body))
            .await?;
        let envelope = response.get_mut("assets").ok_or(INVALID)?;
        let items = std::mem::take(
            envelope
                .get_mut("items")
                .and_then(Value::as_array_mut)
                .ok_or(INVALID)?,
        );
        if items.len() > size {
            return Err(INVALID.into());
        }
        let next = match envelope.get(field) {
            Some(Value::Null) => None,
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => return Err("ページ情報が不正です。完全な一覧として扱いません。".into()),
        };
        Ok((items, next))
    }

    pub(super) async fn fetch(
        &mut self,
        session: &Session,
        ctx: &Context,
        mut body: Value,
    ) -> Result<(Vec<Asset>, bool), String> {
        if session.version.uses_cursor() {
            if let Some(cursor) = &self.cursor {
                body["cursor"] = json!(cursor);
            }
            let (items, next) = self
                .request(session, ctx, body, NORMAL, "nextCursor")
                .await?;
            if let Some(token) = &next
                && !self.seen.insert(token.clone())
            {
                return Err("ページ情報が循環しています。".into());
            }
            self.cursor = next;
            return Ok((decode(items)?, self.cursor.is_some()));
        }
        let mut window = self.pending.pop().unwrap_or_default();
        let mut size = NORMAL;
        loop {
            let (mut items, next) = self
                .request(
                    session,
                    ctx,
                    window.request(body.clone())?,
                    size,
                    "nextPage",
                )
                .await?;
            let mut ids = BTreeSet::new();
            if items.iter().any(|a| {
                a["id"]
                    .as_str()
                    .is_none_or(|id| id.is_empty() || !ids.insert(id))
            }) {
                return Err(INVALID.into());
            }
            if next.is_none() {
                if window.start.is_some() || window.end.is_some() {
                    let dates = window.dates(&items)?;
                    // Both Immich bounds are inclusive. Assign equality to the
                    // right child, even for rows stored at sub-ms precision.
                    items = items
                        .into_iter()
                        .zip(dates)
                        .filter_map(|(a, ms)| (Some(ms) != window.end).then_some(a))
                        .collect();
                    // Every child had at least one owned row when split.
                    if items.is_empty() {
                        return Err(INVALID.into());
                    }
                }
                return Ok((decode(items)?, !self.pending.is_empty()));
            }
            if next.as_deref() != Some("2") || items.is_empty() {
                return Err(INVALID.into());
            }
            if let Some((left, right)) = window.split(&mut window.dates(&items)?) {
                self.pending.push(left);
                window = right;
                size = NORMAL;
            } else if size == NORMAL {
                size = MAX;
            } else {
                return Err("同じ登録日時の写真が多く、Immich の一覧を確定できません。".into());
            }
        }
    }
}

fn decode(items: Vec<Value>) -> Result<Vec<Asset>, String> {
    let rows: Vec<Asset> =
        serde_json::from_value(Value::Array(items)).map_err(|_| "写真一覧の形式が不正です。")?;
    if rows.iter().any(|a| a.id.is_empty()) {
        return Err(INVALID.into());
    }
    Ok(rows)
}
