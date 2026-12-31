//! Immich keeps keywords as tags of its own, attached to an asset by ID.
use super::Session;
use crate::app::Context;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Tag {
    pub id: String,
    /// The full path of a nested tag, such as `旅行/京都`.
    pub value: String,
}

#[derive(Deserialize)]
struct ApiKey {
    permissions: Vec<String>,
}

impl ApiKey {
    fn may_edit_tags(&self, creates: bool) -> bool {
        let holds = |name: &str| self.permissions.iter().any(|p| p == "all" || p == name);
        holds("tag.asset") && (!creates || holds("tag.create"))
    }
}

pub(crate) struct KeywordPlan {
    attach: Vec<Tag>,
    detach: Vec<Tag>,
}

impl Session {
    /// Creates missing tags. Nothing is attached to a photo yet, so a refusal here leaves it
    /// unchanged. The rights are read first, because a refused write would leave the result unknown.
    pub(crate) async fn plan_keywords(
        &self,
        ctx: &Context,
        id: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<KeywordPlan, String> {
        let key: ApiKey = self.json(ctx, "api-keys/me", "GET", None).await?;
        if !key.may_edit_tags(!add.is_empty()) {
            return Err(
                "この API キーにはタグを変更する権限がありません。Immich で tag.create と tag.asset を許可してください。"
                    .into(),
            );
        }
        let current = self
            .metadata_observation(ctx, id)
            .await?
            .tags
            .ok_or("Immich のタグを確認できません。")?;
        let detach: Vec<_> = current
            .into_iter()
            .filter(|tag| remove.contains(&tag.value))
            .collect();
        check_ids(&detach)?;
        let attach = if add.is_empty() {
            Vec::new()
        } else {
            self.json(ctx, "tags", "PUT", Some(json!({"tags": add})))
                .await?
        };
        check_tags(add, &attach)?;
        Ok(KeywordPlan { attach, detach })
    }

    /// The caller durably records `SubmittedUnknown` before these writes.
    pub(crate) async fn write_keywords(
        &self,
        ctx: &Context,
        id: &str,
        plan: &KeywordPlan,
    ) -> Result<(), String> {
        for (method, tags) in [("PUT", &plan.attach), ("DELETE", &plan.detach)] {
            for tag in tags {
                let _: Value = self
                    .json(
                        ctx,
                        &format!("tags/{}/assets", tag.id),
                        method,
                        Some(json!({"ids": [id]})),
                    )
                    .await?;
            }
        }
        Ok(())
    }
}

/// The server chose these IDs, and each becomes part of a route.
fn check_ids(tags: &[Tag]) -> Result<(), String> {
    tags.iter().try_for_each(|tag| super::valid_id(&tag.id))
}

fn check_tags(add: &[String], tags: &[Tag]) -> Result<(), String> {
    check_ids(tags)?;
    if tags.len() != add.len()
        || add
            .iter()
            .any(|word| !tags.iter().any(|tag| tag.value == *word))
    {
        return Err("Immich がこのキーワードをタグとして保存できません。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_needs_the_rights_that_the_edit_uses() {
        let key = |permissions: &[&str]| ApiKey {
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        };
        assert!(key(&["all"]).may_edit_tags(true));
        assert!(key(&["tag.create", "tag.asset"]).may_edit_tags(true));
        assert!(key(&["tag.asset"]).may_edit_tags(false));
        assert!(!key(&["tag.asset"]).may_edit_tags(true));
        assert!(!key(&["tag.create", "asset.update"]).may_edit_tags(false));
    }

    #[test]
    fn a_tag_that_differs_from_the_word_is_never_attached() {
        let tag = |value: &str| Tag {
            id: "11111111-1111-4111-8111-111111111111".into(),
            value: value.into(),
        };
        let words = ["旅行/京都".to_owned()];
        assert!(check_tags(&words, &[tag("旅行/京都")]).is_ok());
        assert!(check_tags(&words, &[tag("京都")]).is_err());
        assert!(check_tags(&words, &[]).is_err());
        assert!(
            check_tags(
                &words,
                &[Tag {
                    id: "../assets".into(),
                    ..tag("旅行/京都")
                }]
            )
            .is_err()
        );
    }
}
