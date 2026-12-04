use std::collections::{BTreeMap, BTreeSet};

use crate::{
    apple_write::{AppleFavoriteWitness, STALE_FAVORITE},
    domain::{AssetKey, Provider, ScanAccess, StoredAsset},
    provider::{Ability, PROVIDERS},
};

use super::Runtime;

impl Runtime<'_> {
    pub(super) async fn favorite(
        &mut self,
        keys: &[AssetKey],
        value: bool,
        expected_apple: &[AppleFavoriteWitness],
    ) -> Result<String, String> {
        let keys: BTreeSet<_> = keys.iter().cloned().collect();
        if keys.is_empty() {
            return Err("写真を選択してください。".into());
        }
        self.ensure_connections(keys.iter().map(|k| k.provider))
            .await?;
        let groups: Vec<(Provider, Vec<AssetKey>)> = PROVIDERS
            .into_iter()
            .map(|provider| {
                let group = keys
                    .iter()
                    .filter(|k| k.provider == provider)
                    .cloned()
                    .collect::<Vec<_>>();
                (provider, group)
            })
            .filter(|(_, group)| !group.is_empty())
            .collect();
        // Validate every current library and access before the first write.
        for (_, group) in &groups {
            self.check_keys(group)?;
        }
        let mut apple_witnesses = BTreeMap::new();
        for witness in expected_apple {
            if witness.key.provider != Provider::Apple
                || !keys.contains(&witness.key)
                || apple_witnesses.insert(&witness.key, witness).is_some()
            {
                return Err(STALE_FAVORITE.into());
            }
        }
        let selected = &keys;
        let current: BTreeMap<_, _> = self
            .state
            .snapshots
            .iter()
            .filter(|snapshot| snapshot.access == ScanAccess::Full)
            .flat_map(|snapshot| {
                snapshot.assets.iter().filter(move |a| {
                    a.key.provider == snapshot.provider
                        && a.key.scope == snapshot.scope
                        && selected.contains(&a.key)
                })
            })
            .map(|asset| (&asset.key, asset))
            .collect();
        for key in &keys {
            let asset = current
                .get(key)
                .ok_or("選択した写真を確認できません。一覧とアクセス権を確認してください。")?;
            if key.provider == Provider::Apple
                && apple_witnesses
                    .get(key)
                    .is_none_or(|witness| !witness.matches(asset))
            {
                return Err(STALE_FAVORITE.into());
            }
        }
        // Every selected library must offer the ability before the first write.
        let registry = self.registry();
        let mut writers = Vec::new();
        for (provider, group) in &groups {
            let writer = registry
                .favorites(*provider)
                .ok_or_else(|| registry.missing(*provider, Ability::Favorite))?;
            writers.push((writer, group));
        }
        for (writer, group) in writers {
            for batch in group.chunks(writer.batch_size().max(1)) {
                let expected: Vec<_> = batch
                    .iter()
                    .filter_map(|key| apple_witnesses.get(key).map(|witness| (*witness).clone()))
                    .collect();
                let result = writer
                    .set_favorite(self.read_io(), batch, value, &expected)
                    .await;
                self.save_favorite_result(batch, value, result).await?;
                self.progress(writer.saved_status());
            }
        }
        Ok(format!("{} 件のお気に入りを変更しました。", keys.len()))
    }

    async fn save_favorite_result(
        &mut self,
        keys: &[AssetKey],
        value: bool,
        result: Result<Vec<StoredAsset>, String>,
    ) -> Result<(), String> {
        let provider = self.check_keys(keys)?;
        let result = result.and_then(|fresh| {
            let returned: BTreeSet<_> = fresh.iter().map(|a| &a.key).collect();
            if fresh.len() != keys.len()
                || returned.len() != fresh.len()
                || returned != keys.iter().collect()
                || fresh.iter().any(|a| a.is_favorite != value)
            {
                return Err(
                    "お気に入りの保存結果を確認できません。一覧を更新してください。".into(),
                );
            }
            Ok(fresh)
        });
        self.finish_verified_write(provider, result).await
    }
}
