use super::{Asset, Session};
use crate::{
    app::Context,
    trash::{TrashIdentity, TrashItem},
};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;

#[derive(Deserialize)]
struct Config {
    trash: Policy,
}
#[derive(Deserialize)]
struct Policy {
    enabled: bool,
    days: u32,
}
#[derive(Deserialize)]
struct Features {
    trash: bool,
}
#[derive(Deserialize)]
struct LegacyConfig {
    #[serde(rename = "trashDays")]
    days: u32,
}
#[derive(Deserialize)]
struct Restored {
    count: usize,
}

impl Session {
    pub fn supports_trash(&self) -> Result<(), String> {
        if !self.version.uses_cursor()
            && (self.version.major, self.version.minor, self.version.patch) != (2, 7, 5)
        {
            return Err("この操作には Immich 2.7.5 または 3.2 以降の 3.x が必要です。".into());
        }
        Ok(())
    }
    pub async fn trash_retention(&self, ctx: &Context) -> Result<u32, String> {
        self.supports_trash()?;
        let policy = if self.version.uses_cursor() {
            self.json::<Config>(ctx, "config", "GET", None).await?.trash
        } else {
            // A positive day count alone does not imply that trash is enabled.
            let features: Features = self.json(ctx, "server/features", "GET", None).await?;
            let config: LegacyConfig = self.json(ctx, "server/config", "GET", None).await?;
            Policy {
                enabled: features.trash,
                days: config.days,
            }
        };
        if !policy.enabled || policy.days == 0 {
            return Err("ゴミ箱が無効、または保持日数が0日のため削除を開始しません。".into());
        }
        Ok(policy.days)
    }
    pub(crate) async fn owned_asset(&self, ctx: &Context, id: &str) -> Result<Asset, String> {
        super::valid_id(id)?;
        let asset: Asset = self.json(ctx, &format!("assets/{id}"), "GET", None).await?;
        if asset.id != id || asset.owner_id != self.user_id {
            return Err("写真の保存先または所有者を確認できません。".into());
        }
        Ok(asset)
    }
    pub async fn list_trash(&self, ctx: &Context, now: f64) -> Result<Vec<TrashItem>, String> {
        self.supports_trash()?;
        if !now.is_finite() || super::date_string(now).is_empty() {
            return Err("一覧の日時が不正です。".into());
        }
        let mut items = Vec::new();
        let mut ids = BTreeSet::new();
        let cutoff = super::date_string(now);
        let queries = if self.version.uses_cursor() {
            vec![
                json!({"filter":{"trashedAt":{"ne":null},"createdAt":{"lte":cutoff}},"orderBy":{"field":"fileCreatedAt","direction":"desc"}}),
            ]
        } else {
            // The legacy API defaults to timeline. Include archived items,
            // never expand the query to locked assets.
            ["timeline","archive"].map(|view| json!({"visibility":view, "trashedBefore":cutoff, "createdBefore":cutoff})).to_vec()
        };
        for body in queries {
            let mut pages = super::search::SearchPages::trash();
            loop {
                let (rows, more) = pages.fetch(self, ctx, body.clone()).await?;
                let page = super::search::decode(rows)?;
                for asset in page {
                    // Metadata searches also include timeline partners. Only our own
                    // rows are actionable, but partner rows must not end pagination.
                    if asset.owner_id != self.user_id {
                        continue;
                    }
                    if !asset.is_trashed {
                        return Err("ゴミ箱の状態が一致しません。".into());
                    }
                    super::valid_id(&asset.id)?;
                    let identity = TrashIdentity::from_asset(&self.scope, &asset)?;
                    let record = asset.record(&self.scope, None, None);
                    if !ids.insert(asset.id.clone()) {
                        return Err("ゴミ箱一覧に重複した写真があります。".into());
                    }
                    items.push(TrashItem {
                        asset: record,
                        identity,
                    });
                }
                if !more {
                    break;
                }
            }
        }
        Ok(items)
    }
    pub(crate) async fn restore_selected(
        &self,
        ctx: &Context,
        ids: &[String],
    ) -> Result<(), String> {
        self.supports_trash()?;
        if ids.is_empty() || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            return Err("復元対象が不正です。".into());
        }
        for id in ids {
            super::valid_id(id)?;
        }
        let result: Restored = self
            .json(
                ctx,
                "trash/restore/assets",
                "POST",
                Some(json!({"ids":ids})),
            )
            .await?;
        if result.count != ids.len() {
            return Err("復元件数の応答が一致しません。再送せず結果を確認してください。".into());
        }
        Ok(())
    }
}
