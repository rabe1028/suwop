use super::{
    GalleryDestinationKey, Provider, ReadTx, Result, ScopeCount, SessionSnapshot, bounded,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashSummary {}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashCounts {
    pub verified: Option<GalleryDestinationKey>,
    pub scopes: Vec<ScopeCount>,
    pub pending: u32,
    pub pending_apple: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashPage {
    pub scope: GalleryDestinationKey,
    pub after: Option<i64>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashRow {
    pub verified: bool,
    pub ordinal: i64,
    pub item: crate::trash::TrashItem,
}
impl TrashSummary {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<TrashCounts> {
        use suwop_repository::journal::JournalFamily;
        Ok(TrashCounts {
            verified: s
                .verified_trash
                .as_ref()
                .map(|scope| GalleryDestinationKey {
                    provider: Provider::Immich,
                    scope: scope.clone(),
                }),
            scopes: tx
                .trash_counts(s.apple_ok)?
                .into_iter()
                .map(|(provider, scope, count)| ScopeCount {
                    key: GalleryDestinationKey { provider, scope },
                    count,
                })
                .collect(),
            pending: tx.history_count(JournalFamily::Trash)?,
            pending_apple: if s.apple_ok {
                tx.history_count(JournalFamily::AppleTrash)?
            } else {
                0
            },
        })
    }
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashWindow {
    pub rows: Vec<TrashRow>,
    pub next: Option<i64>,
}
impl TrashPage {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, seq: u64) -> Result<Vec<TrashRow>> {
        Ok(self.window(tx, s, seq)?.rows)
    }
    pub fn window(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<TrashWindow> {
        bounded(self.limit, 200)?;
        if !s.apple_ok && self.scope.provider == Provider::Apple {
            return Ok(TrashWindow {
                rows: vec![],
                next: None,
            });
        }
        let mut rows: Vec<_> = tx
            .trash_rows(
                self.scope.provider,
                &self.scope.scope,
                self.after,
                self.limit + 1,
            )?
            .into_iter()
            .map(|(ordinal, item)| TrashRow {
                ordinal,
                item,
                verified: self.scope.provider == Provider::Immich
                    && s.verified_trash.as_ref() == Some(&self.scope.scope),
            })
            .collect();
        let next = if rows.len() > self.limit as usize {
            rows.pop();
            rows.last().map(|r| r.ordinal)
        } else {
            None
        };
        Ok(TrashWindow { rows, next })
    }
}
