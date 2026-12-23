use super::{CatalogAccess, Runtime};
use crate::{
    app::{ShellOperation, io},
    domain::{AssetKey, Provider, StoredAsset},
    immich::valid_id,
    trash::{
        AppleTrashInspection, AppleTrashOperation, AppleTrashOutcome, AppleTrashPrompt,
        AppleTrashResult, AppleTrashVisibility, validate_apple_trash,
        validate_apple_trash_operation, validate_ordinary_apple_trash,
    },
};
use std::collections::BTreeSet;

impl Runtime<'_> {
    pub(super) async fn inspect_apple_trash(
        &self,
        keys: &[AssetKey],
    ) -> Result<AppleTrashInspection, String> {
        self.check_content_generation(keys)?;
        let snapshot: AppleTrashInspection = io(
            self.ctx,
            ShellOperation::AppleTrashInspect {
                scope: self.roster.apple_scope.clone(),
                keys: keys.to_vec(),
            },
        )
        .await?;
        self.check_content_generation(keys)?;
        if snapshot.scope != self.roster.apple_scope
            || !snapshot.full_access
            || snapshot
                .assets
                .iter()
                .any(|a| !keys.contains(&a.asset.key) || !a.full_access)
            || snapshot
                .assets
                .iter()
                .map(|a| &a.asset.key)
                .collect::<BTreeSet<_>>()
                .len()
                != snapshot.assets.len()
        {
            return Err(
                "写真 ID とフルアクセスを確認できません。見えない写真を削除済みとは扱いません。"
                    .into(),
            );
        }
        Ok(snapshot)
    }
    pub(super) async fn trash_apple(
        &mut self,
        keys: &[AssetKey],
        id: &str,
        paired: Option<(&crate::trash::TrashOperation, &[StoredAsset])>,
    ) -> Result<String, String> {
        valid_id(id)?;
        if self.check_keys(keys)? != Provider::Apple {
            return Err("Apple Photos の写真を選択してください。".into());
        }
        if self.records.pending_apple_trash.iter().any(|o| o.id == id) {
            return Err("この操作の記録がすでにあります。削除は再送しません。".into());
        }
        let expected: Vec<_> = self.current_assets(keys, CatalogAccess::Full)?;
        if let Some((_, verified)) = paired {
            validate_apple_trash(verified, &expected)?;
        }
        let first = self.inspect_apple_trash(keys).await?;
        validate_ordinary_apple_trash(&expected, &first.assets)?;
        let confirmed: bool = io(
            self.ctx,
            ShellOperation::ConfirmAppleTrash {
                prompt: AppleTrashPrompt {
                    both: paired.is_some(),
                    keys: keys.to_vec(),
                    scope: self.roster.apple_scope.clone(),
                    names: expected.iter().map(|a| a.name.clone()).collect(),
                },
            },
        )
        .await?;
        self.check_content_generation(keys)?;
        if !confirmed {
            return Ok("Apple Photos の削除をキャンセルしました。".into());
        }
        let fresh = self.inspect_apple_trash(keys).await?;
        validate_ordinary_apple_trash(&expected, &fresh.assets)?;
        let expected = if let Some((remote, verified)) = paired {
            // Re-read the exact remote trash identities after the second prompt.
            self.read_trash_result(self.session()?, remote).await?;
            self.check_content_generation(keys)?;
            let final_assets = self.current_assets(keys, CatalogAccess::Full)?;
            validate_apple_trash(verified, &final_assets)?;
            verified.to_vec()
        } else {
            self.export_for_trash(keys, id, &expected).await?
        };
        let operation = AppleTrashOperation {
            id: id.into(),
            scope: self.roster.apple_scope.clone(),
            assets: expected.clone(),
            outcome: AppleTrashOutcome::Unknown,
            visibility: None,
        };
        self.save_row(&operation, true, &[])?;
        self.records.pending_apple_trash.push(operation.clone());
        self.check_content_generation(keys)?;
        // Any error/cancellation from this point is ambiguous and retains the fence.
        let result = self
            .apply_apple_trash(&expected)
            .await
            .and_then(|result| {
                self.record_apple_trash(operation, result.applied)?;
                Ok(result)
            })
            .inspect_err(|_| self.invalidate(Provider::Apple))?;
        if !result.applied {
            return Err(result
                .error
                .unwrap_or("PhotoKit は削除を適用しませんでした。".into()));
        }
        Ok(format!(
            "Apple Photos が {} 件の削除を受け付けました。復元は Apple Photos の「最近削除した項目」で確認してください。",
            keys.len()
        ))
    }
    pub(super) async fn export_for_trash(
        &mut self,
        keys: &[AssetKey],
        id: &str,
        expected: &[StoredAsset],
    ) -> Result<Vec<StoredAsset>, String> {
        self.progress(
            "削除前に原本を照合しています。iCloud の原本はダウンロードされる場合があります。",
        );
        self.workspace(id).await?;
        let bundle = self.export(keys, "trash-originals").await?;
        self.check_content_generation(keys)?;
        validate_apple_trash(expected, &bundle.assets)?;
        if bundle.assets.iter().any(|a| !a.fingerprints_complete()) {
            return Err("原本の識別情報を取得できません。削除は開始しません。".into());
        }
        // A concurrent history commit can withdraw the grant or change a
        // selected row while PhotoKit is fetching an iCloud original.
        let current = self.current_assets(keys, CatalogAccess::Full)?;
        validate_apple_trash(&current, &bundle.assets)?;
        Ok(bundle.assets)
    }
    fn record_apple_trash(
        &mut self,
        operation: AppleTrashOperation,
        applied: bool,
    ) -> Result<(), String> {
        let id = operation.id.clone();
        let mut pending = operation;
        pending.outcome = if applied {
            AppleTrashOutcome::Applied
        } else {
            AppleTrashOutcome::NotApplied
        };
        self.save_row(&pending, false, &[])?;
        *self
            .records
            .pending_apple_trash
            .last_mut()
            .ok_or(crate::journal_store::ERROR)? = pending;
        self.finish_apple_trash(&id)
    }
    async fn apply_apple_trash(
        &mut self,
        assets: &[StoredAsset],
    ) -> Result<AppleTrashResult, String> {
        io(
            self.ctx,
            ShellOperation::AppleTrashApply {
                assets: assets.to_vec(),
            },
        )
        .await
    }
    fn finish_apple_trash(&mut self, id: &str) -> Result<(), String> {
        let operation = self
            .records
            .pending_apple_trash
            .iter()
            .find(|o| o.id == id && (o.outcome != AppleTrashOutcome::Unknown))
            .cloned()
            .ok_or("削除の成功応答が保存されていません。")?;
        self.validate_apple_trash_journal(&operation)?;
        let rev = self
            .revisions
            .get(&operation)
            .ok_or(crate::journal_store::ERROR)?;
        self.catalog
            .persist_removal_with::<AppleTrashOperation>(id, rev, |tx| {
                if operation.outcome == AppleTrashOutcome::Applied {
                    for asset in &operation.assets {
                        tx.remove_assets(std::slice::from_ref(&asset.key))?;
                    }
                }
                tx.invalidate_albums(Provider::Apple, Some(&operation.scope))
            })
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        // The transaction already removed exactly the acknowledged keys.
        // Do not close or re-grant the library for unrelated photos.
        self.access
            .revoke_albums(Some(Provider::Apple), Some(&operation.scope));
        self.records.pending_apple_trash.retain(|o| o.id != id);
        Ok(())
    }
    pub(super) async fn resolve_apple_trash(&mut self, id: &str) -> Result<String, String> {
        let operation = self
            .records
            .pending_apple_trash
            .iter()
            .find(|o| o.id == id)
            .cloned()
            .ok_or("確認する削除記録がありません。")?;
        self.validate_apple_trash_journal(&operation)?;
        if operation.outcome != AppleTrashOutcome::Unknown {
            self.finish_apple_trash(id)?;
            return Ok(
                "保存された PhotoKit の応答から削除記録を完了しました。一覧を更新してください。"
                    .into(),
            );
        }
        let keys: Vec<_> = operation.assets.iter().map(|a| a.key.clone()).collect();
        let snapshot = self.inspect_apple_trash(&keys).await?;
        let (visibility, description) = match snapshot.assets.len() {
            0 => (
                AppleTrashVisibility::Absent,
                "対象は通常のライブラリで見つかりませんでした。",
            ),
            n if n == keys.len() => (
                AppleTrashVisibility::Present,
                "対象は通常のライブラリに見えています。",
            ),
            _ => (
                AppleTrashVisibility::Mixed,
                "対象の一部だけが通常のライブラリに見えています。",
            ),
        };
        let mut updated = operation;
        updated.visibility = Some(visibility);
        self.save_row(&updated, false, &[])?;
        self.records
            .pending_apple_trash
            .iter_mut()
            .find(|o| o.id == id)
            .ok_or("削除記録がありません。")?
            .visibility = Some(visibility);
        Ok(format!(
            "{description}削除の成功・最近削除した項目への所属・復元可能性は確認できません。削除は再送せず記録を保持します。Apple Photos で確認してください。"
        ))
    }
    fn validate_apple_trash_journal(&self, operation: &AppleTrashOperation) -> Result<(), String> {
        if self
            .records
            .pending_apple_trash
            .iter()
            .filter(|o| o.id == operation.id)
            .count()
            != 1
        {
            return Err("削除記録の操作 ID が重複しています。".into());
        }
        validate_apple_trash_operation(operation, &self.roster.apple_scope)
    }
    pub(super) fn check_apple_trash_keys(&self, keys: &[AssetKey]) -> Result<(), String> {
        let records = self
            .catalog
            .read(|tx| {
                keys.iter()
                    .map(|key| tx.asset(key))
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|_| crate::journal_store::ERROR)?;
        if self
            .catalog
            .read(|tx| {
                let mut after = None;
                loop {
                    let page = tx.journal_page::<AppleTrashOperation>(after, 128)?;
                    if page.is_empty() {
                        return Ok(false);
                    }
                    for (id, row) in page {
                        after = Some(id);
                        if row.value.assets.iter().any(|pending| {
                            keys.contains(&pending.key)
                                || records
                                    .iter()
                                    .flatten()
                                    .any(|a| !a.checksums().is_disjoint(&pending.checksums()))
                        }) {
                            return Ok(true);
                        }
                    }
                }
            })
            .map_err(|_| crate::journal_store::ERROR)?
        {
            return Err("Apple Photos の削除結果が不明です。書き込みは再送しません。Apple Photos で確認してください。".into());
        }
        Ok(())
    }
}
