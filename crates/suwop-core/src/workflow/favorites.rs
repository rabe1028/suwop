use std::collections::{BTreeMap, BTreeSet};

use crate::{
    apple_write::{AppleFavoriteWitness, STALE_FAVORITE},
    domain::{AssetKey, Provider, ScanAccess, StoredAsset},
    provider::{Ability, offers, unsupported},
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
        let mut groups: BTreeMap<(Provider, String), Vec<AssetKey>> = BTreeMap::new();
        for key in &keys {
            if !offers(key.provider, Ability::Favorite) {
                return Err(unsupported(key.provider, Ability::Favorite));
            }
            groups
                .entry((key.provider, key.scope.clone()))
                .or_default()
                .push(key.clone());
        }
        // Validate every account's fences before authentication or any write.
        for group in groups.values() {
            self.check_content_keys(group)?;
            self.check_key_fences(group)?;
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
        // Resolve and authenticate every selected account before the first write.
        let mut writers = Vec::new();
        for ((provider, scope), group) in groups {
            let registry = self.registry_for_scope(provider, &scope).await?;
            if registry.favorites(provider).is_none() {
                return Err(registry.missing(provider, Ability::Favorite));
            }
            writers.push((provider, registry, group));
        }
        for (provider, registry, group) in writers {
            let writer = registry
                .favorites(provider)
                .ok_or_else(|| registry.missing(provider, Ability::Favorite))?;
            for batch in group.chunks(writer.batch_size().max(1)) {
                self.check_content_keys(batch)?;
                self.check_key_fences(batch)?;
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
        self.check_key_fences(keys)?;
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
        self.finish_verified_write(keys, result).await
    }
}
