//! One copy per foreground workflow. Persist a pause *before* any outbound
//! write. A crash or lost acknowledgement must never queue an automatic retry.
use super::{AssetKey, Provider, Runtime, ScanAccess, TransferBundle, TransferIntent};
use crate::{
    browser::GalleryDestinationKey as Target,
    domain::{ImmichStackState, ResourceRole},
    query::{
        CopyMode, RawGap,
        copy::{self, CONFIG, Rule},
    },
};
use suwop_repository::{StoreError, WriteTx};

const STALE: &str = "自動コピーの対象が変わりました。一覧と接続設定を確認してください。";

pub(super) struct Plan {
    target: Target,
    expected: Option<RawGap>,
    approved: Option<crate::domain::StoredAsset>,
}

pub(super) enum Decision {
    Skip,
    Transfer(Option<AssetKey>),
}

pub(super) fn forget(
    tx: &mut WriteTx<'_>,
    provider: Provider,
    scope: &str,
) -> Result<(), StoreError> {
    if let Some(mut row) = tx.read().kv::<Vec<Rule>>(CONFIG)? {
        row.value
            .retain(|r| r.target.provider != provider || r.target.scope != scope);
        tx.put_kv(CONFIG, &row.value, Some(row.rev))?;
    }
    Ok(())
}

impl Runtime<'_> {
    fn save_rule(&self, target: &Target, rule: Option<Rule>) -> Result<(), String> {
        self.catalog
            .write(|tx| {
                let row = tx.read().kv::<Vec<Rule>>(CONFIG)?;
                let rev = row.as_ref().map(|r| r.rev);
                let mut rows = row.map_or_else(Vec::new, |r| r.value);
                rows.retain(|r| r.target != *target);
                if let Some(rule) = rule {
                    rows.push(rule);
                }
                tx.put_kv(CONFIG, &rows, rev)?;
                Ok(())
            })
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        Ok(())
    }

    pub(super) fn check_copy_scope(&self, target: &Target) -> Result<(), String> {
        if self
            .access
            .access(Provider::Apple, &self.roster.apple_scope)
            != ScanAccess::Full
            || self.access.access(target.provider, &target.scope) != ScanAccess::Full
            || !(match target.provider {
                Provider::Apple => false,
                Provider::Immich => self
                    .roster
                    .immich_connections
                    .iter()
                    .any(|c| c.scope == target.scope),
                Provider::Amazon => self
                    .roster
                    .amazon_connections
                    .iter()
                    .any(|c| c.scope == target.scope),
            })
        {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub(super) fn set_copy(&self, target: &Target, mode: CopyMode) -> Result<String, String> {
        if mode == CopyMode::Off {
            self.save_rule(target, None)?;
            return Ok("自動コピーを停止しました。".into());
        }
        self.check_copy_scope(target)?;
        if matches!(mode, CopyMode::RawGaps | CopyMode::RawThenNew)
            && target.provider != Provider::Immich
        {
            return Err(STALE.into());
        }
        let apple = self.roster.apple_scope.clone();
        let mut rule = self
            .catalog
            .read(|tx| {
                if let Some(r) = copy::rules(tx)?
                    .into_iter()
                    .find(|r| r.target == *target && r.apple == apple && r.mode == mode)
                {
                    return Ok(r);
                }
                let raw_through = if mode == CopyMode::RawThenNew {
                    Some(tx.latest_apple_pk(&apple)?)
                } else {
                    None
                };
                let after = if mode == CopyMode::NewOnly {
                    tx.latest_apple_pk(&apple)?
                } else {
                    0
                };
                Ok(Rule {
                    apple,
                    target: target.clone(),
                    mode: if raw_through == Some(0) {
                        CopyMode::NewOnly
                    } else {
                        mode
                    },
                    after,
                    raw_through,
                    interruptions: 0,
                    copied: 0,
                    skipped: 0,
                    paused: false,
                })
            })
            .map_err(|_| STALE)?;
        rule.paused = false;
        rule.interruptions = 0;
        self.save_rule(target, Some(rule))?;
        Ok("Apple Photosからの自動コピーを設定しました。".into())
    }

    fn copy_candidate(
        &self,
        keys: &[AssetKey],
        target: &Target,
        manual: Option<&RawGap>,
    ) -> Result<(Option<Rule>, i64, Option<RawGap>), String> {
        self.catalog
            .read(|tx| {
                let (rule, after) = if manual.is_some() {
                    (None, 0)
                } else {
                    let rule = copy::rules(tx)?
                        .into_iter()
                        .find(|r| {
                            r.target == *target && !r.paused && r.apple == self.roster.apple_scope
                        })
                        .ok_or(StoreError::Stale)?;
                    let (after, next) = rule.step(tx)?;
                    if after <= rule.after || next.as_slice() != keys {
                        return Err(StoreError::Stale);
                    }
                    (Some(rule), after)
                };
                if keys.is_empty() && rule.is_some() {
                    return Ok((rule, after, None));
                }
                let [key] = keys else {
                    return Err(StoreError::Invalid);
                };
                let a = tx.asset(key)?.ok_or(StoreError::Stale)?;
                if key.scope != self.roster.apple_scope
                    || !copy::source_ok(tx, &a)?
                    || copy::held(tx, &a, target)?
                {
                    return Err(StoreError::Stale);
                }
                let expected = copy::gap(tx, &a, target)?;
                if let Some(row) = manual
                    && expected.as_ref() != Some(row)
                {
                    return Err(StoreError::Stale);
                }
                Ok((rule, after, expected))
            })
            .map_err(|_| STALE.to_owned())
    }

    /// Confirm an interrupted Copy using published, ordinary reads only.
    /// Neither uploads nor stack creation are allowed on this path.
    pub(super) async fn verify_originals(
        &mut self,
        keys: &[AssetKey],
        id: &str,
        workspace: &str,
    ) -> Result<String, String> {
        if !self.records.upload_intents.is_empty() || !self.records.pending_uploads.is_empty() {
            return Err(STALE.into());
        }
        let (saved, destination) = self
            .catalog
            .read(|tx| {
                let saved = tx.receipt(id)?.ok_or(StoreError::Stale)?;
                let receipt = &saved.value;
                let [source] = receipt.source.as_slice() else {
                    return Err(StoreError::Stale);
                };
                if receipt.phase != super::TransferPhase::Copying
                    || receipt.intent != TransferIntent::Copy
                    || receipt.destination_provider != Provider::Immich
                    || !receipt.destination.is_empty()
                    || keys != std::slice::from_ref(&source.key)
                    || source.key.scope != self.roster.apple_scope
                    || !copy::source_ok(tx, source)?
                    || !tx.asset(&source.key)?.is_some_and(|a| {
                        a.revision == source.revision
                            && a.originals().eq(source.originals())
                            && a.content_visible()
                    })
                {
                    return Err(StoreError::Stale);
                }
                let mut destination = Vec::new();
                for r in source.originals() {
                    let rows = tx.original_matches(
                        Provider::Immich,
                        &receipt.destination_scope,
                        r.sha1.as_deref().ok_or(StoreError::Stale)?,
                    )?;
                    let [asset] = rows.as_slice() else {
                        return Err(StoreError::Stale);
                    };
                    if !tx.can_operate(&asset.key, true)?
                        || asset.originals().count() != 1
                        || !asset
                            .originals()
                            .any(|m| m.bytes == r.bytes && m.role == r.role)
                    {
                        return Err(StoreError::Stale);
                    }
                    destination.push(asset.key.clone());
                }
                Ok((saved, destination))
            })
            .map_err(|_| STALE)?;
        let receipt = saved.value;
        self.check_copy_scope(&Target {
            provider: Provider::Immich,
            scope: receipt.destination_scope.clone(),
        })?;
        self.workspace(workspace).await?;
        let fresh = self.export(&destination, "verify").await?;
        self.check_content_generation(keys)?;
        let verified = crate::transfer_lifecycle::verify_copy(&receipt, &destination, &fresh)?;
        super::raw_stack::verify_move_pairs(&receipt, &fresh)?;
        let step = crate::transfer_lifecycle::reduce(
            &receipt,
            super::LifecycleEvent::CopyVerified(verified),
        )?;
        self.catalog
            .persist_receipt_result(&step.receipt, saved.rev)
            .map_err(|e| self.receipt_error(e))?;
        Ok("保存済みの原本を再確認しました。".into())
    }

    /// One explicit selection. A changed source, partial overlap, or old
    /// receipt requires a new review. Never convert it into a gap repair.
    pub(super) async fn copy_originals(
        &mut self,
        keys: &[AssetKey],
        target: &Target,
        revision: &str,
        originals: &[(ResourceRole, String, u64)],
        id: &str,
        now: f64,
    ) -> Result<String, String> {
        let [key] = keys else {
            return Err(STALE.into());
        };
        if key.provider != Provider::Apple
            || target.provider != Provider::Immich
            || key.scope != self.roster.apple_scope
            || originals.is_empty()
        {
            return Err(STALE.into());
        }
        self.check_copy_scope(target)?;
        let approved = self
            .catalog
            .read(|tx| {
                let a = tx.asset(key)?.ok_or(StoreError::Stale)?;
                if !copy::source_ok(tx, &a)?
                    || !a.fingerprints_complete()
                    || a.revision != revision
                    || !a
                        .originals()
                        .map(|r| (r.role, r.sha1.as_deref(), r.bytes))
                        .eq(originals
                            .iter()
                            .map(|(role, hash, bytes)| (*role, Some(hash.as_str()), Some(*bytes))))
                    || !tx.receipts_touching(keys)?.is_empty()
                    || copy::overlaps(tx, &a, target)?
                {
                    return Err(StoreError::Stale);
                }
                Ok(a)
            })
            .map_err(|_| STALE)?;
        self.copy_plan = Some(Plan {
            target: target.clone(),
            expected: None,
            approved: Some(approved),
        });
        self.copy_to_scoped(keys, target, TransferIntent::Copy, id, now)
            .await?;
        Ok("指定した原本をコピーし、保存先で検証しました。".into())
    }

    pub(super) async fn copy_next(
        &mut self,
        keys: &[AssetKey],
        target: &Target,
        manual: Option<&RawGap>,
        id: &str,
        now: f64,
    ) -> Result<String, String> {
        self.check_copy_scope(target)?;
        if let Some(row) = manual
            && let Some(raw) = &row.resume_raw
        {
            if keys != std::slice::from_ref(&row.source)
                || row.source.scope != self.roster.apple_scope
            {
                return Err(STALE.into());
            }
            return self.resume_raw_pair(target, row, raw, id).await;
        }
        let (mut rule, after, expected) = self.copy_candidate(keys, target, manual)?;
        if !keys.is_empty() {
            if let Some(r) = &mut rule {
                r.paused = true;
                self.save_rule(target, Some(r.clone()))?;
            }
            self.copy_plan = Some(Plan {
                target: target.clone(),
                expected,
                approved: None,
            });
            if let Err(error) = self
                .copy_to_scoped(keys, target, TransferIntent::Copy, id, now)
                .await
            {
                // Fetching an iCloud original can emit PHChange. Re-enter from
                // the unchanged cursor only before receipt admission. A saved
                // receipt may precede a remote write with a lost response.
                if let Some(mut r) = rule
                    && r.interruptions < 2
                    && self.read_io().check_apple().as_ref().err() == Some(&error)
                    && self
                        .catalog
                        .read(|tx| tx.receipt(id))
                        .is_ok_and(|row| row.is_none())
                {
                    r.interruptions += 1;
                    r.paused = false;
                    self.save_rule(target, Some(r))?;
                    return Ok(
                        "写真の変更を検出したため、送信前に原本とアクセスを再確認します。".into(),
                    );
                }
                return Err(error);
            }
        }
        let skipped = self.copy_plan.is_some();
        if let Some(mut r) = rule {
            r.after = after;
            r.interruptions = 0;
            if r.raw_through == Some(after) {
                r.mode = CopyMode::NewOnly;
                r.raw_through = None;
            }
            r.paused = false;
            r.skipped += u32::from(skipped);
            r.copied += u32::from(!keys.is_empty() && !skipped);
            self.save_rule(target, Some(r))?;
        }
        Ok(if keys.is_empty() || skipped {
            "コピーが必要な原本を確認しました。"
        } else {
            "コピー先の原本を検証しました。Apple Photosの原本は残っています。"
        }
        .into())
    }

    /// Explicit repair only. No asset upload path, new receipt or Move authority.
    async fn resume_raw_pair(
        &mut self,
        target: &Target,
        row: &RawGap,
        raw: &AssetKey,
        id: &str,
    ) -> Result<String, String> {
        let source = std::slice::from_ref(&row.source);
        let keys = [row.jpeg.clone(), raw.clone()];
        self.check_catalog_source(source)?;
        self.check_catalog_source(&keys)?;
        self.check_sources(source)?;
        let [pending] = self.records.pending_uploads.as_slice() else {
            return Err(STALE.into());
        };
        if pending.key != *raw || !self.records.upload_intents.is_empty() {
            return Err(STALE.into());
        }
        let pending = pending.clone();
        let saved = self
            .catalog
            .read(|tx| {
                let asset = tx.asset(&row.source)?.ok_or(StoreError::Stale)?;
                if copy::manual_gap(tx, &asset, target)?.as_ref() != Some(row) {
                    return Err(StoreError::Stale);
                }
                let mut matches = tx.receipts_touching(source)?.into_iter().filter(|r| {
                    r.phase == super::TransferPhase::Copying
                        && r.intent == TransferIntent::Copy
                        && r.destination_provider == Provider::Immich
                        && r.destination_scope == target.scope
                        && r.source.as_slice() == std::slice::from_ref(&pending.source)
                        && r.signatures.contains(&pending.signature)
                });
                let receipt = matches.next().ok_or(StoreError::Stale)?;
                if matches.next().is_some() {
                    return Err(StoreError::Stale);
                }
                tx.receipt(&receipt.id)?.ok_or(StoreError::Stale)
            })
            .map_err(|_| STALE)?;
        let receipt = saved.value;
        self.workspace(id).await?;
        let bundle = self.export(source, "source").await?;
        let [apple] = bundle.assets.as_slice() else {
            return Err(STALE.into());
        };
        if !apple.same_content_evidence(&pending.source)
            || bundle.signatures() != receipt.signatures
        {
            return Err(STALE.into());
        }
        let file = bundle
            .files
            .iter()
            .find(|f| f.resource == pending.resource && f.signature == pending.signature)
            .ok_or(STALE)?;
        let pair = self.export(&keys, "pair").await?;
        crate::transfer_lifecycle::verify_copy(&receipt, &keys, &pair)?;
        if pair.assets.iter().any(|a| {
            a.immich_stack != ImmichStackState::Unstacked
                || a.immich_visibility != Some(suwop_repository::model::ImmichVisibility::Timeline)
                || a.originals().count() != 1
        }) {
            return Err(STALE.into());
        }
        self.check_transfer_trash(&bundle.assets, Some((Provider::Immich, &target.scope)))?;
        self.check_transfer_trash(&pair.assets, None)?;
        self.check_content_generation(source)?;
        let backend =
            super::ImmichBackend::new(self.immich_session_for_scope(&target.scope).await?);
        self.scoped_import = Some(target.clone());
        let result = backend
            .resume_upload(&self.read_io(), self, file, &pending)
            .await;
        self.scoped_import = None;
        if result? != raw.asset_id {
            return Err(STALE.into());
        }
        self.finish_verified_copy(&receipt, &keys, saved.rev)
            .await?;
        Ok("送信済みのRAWとJPEGを確認し、スタックにしました。".into())
    }

    async fn amazon_overlap(&self, bundle: &TransferBundle, scope: &str) -> Result<bool, String> {
        for file in &bundle.files {
            crate::amazon::formats::check_resource(&file.resource)?;
            let hash: crate::amazon::Hash = super::io(
                self.ctx,
                super::ShellOperation::AmazonHashFile {
                    path: file.path.clone(),
                },
            )
            .await?;
            if hash.signature != file.signature {
                return Err(STALE.into());
            }
            if self
                .catalog
                .read(|tx| tx.amazon_overlap(scope, &hash.md5, hash.signature.bytes))
                .map_err(|_| STALE)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn confirm_export(&self, a: &crate::domain::StoredAsset) -> Result<(), String> {
        use crate::app::{Event, ShellOperation, io};
        // A download can enqueue a history notice after its last byte. This
        // delay only reduces false interruptions. The observation below,
        // under the restored generation fence, is mandatory even without it.
        let _: serde_json::Value = io(self.ctx, ShellOperation::Wait { milliseconds: 500 }).await?;
        self.ctx.send_event(Event::OriginalsExported);
        let keys = std::slice::from_ref(&a.key);
        self.check_content_generation(keys)?;
        let observed: Vec<crate::domain::AppleDescription> = io(
            self.ctx,
            ShellOperation::AppleMetadataObserve {
                keys: keys.to_vec(),
            },
        )
        .await?;
        self.check_content_generation(keys)?;
        let [crate::domain::AppleDescription { asset: fresh, .. }] = observed.as_slice() else {
            return Err(STALE.into());
        };
        if fresh.key != a.key
            || fresh.revision != a.revision
            || !fresh.content_visible()
            || !fresh.inventory_complete
            || fresh.is_offline
            || !fresh
                .originals()
                .map(|r| (&r.id, &r.name, r.role))
                .eq(a.originals().map(|r| (&r.id, &r.name, r.role)))
        {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub(super) async fn verify_plan(
        &self,
        bundle: &TransferBundle,
        plan: &Plan,
    ) -> Result<Decision, String> {
        let [a] = bundle.assets.as_slice() else {
            return Err(STALE.into());
        };
        if plan.approved.is_some() {
            self.confirm_export(a).await?;
        }
        self.check_copy_scope(&plan.target)?;
        let (gap, overlap) = self
            .catalog
            .read(|tx| {
                if !copy::source_ok(tx, a)? || !a.fingerprints_complete() {
                    return Err(StoreError::Stale);
                }
                Ok((
                    copy::gap(tx, a, &plan.target)?,
                    copy::overlaps(tx, a, &plan.target)?,
                ))
            })
            .map_err(|_| STALE)?;
        if let Some(approved) = &plan.approved {
            if overlap
                || gap.is_some()
                || a.key != approved.key
                || a.revision != approved.revision
                || !a.originals().eq(approved.originals())
            {
                return Err(STALE.into());
            }
            return Ok(Decision::Transfer(None));
        }
        if plan.expected.is_some() && gap != plan.expected {
            return Err(STALE.into());
        }
        let Some(gap) = gap else {
            return Ok(
                if overlap
                    || (plan.target.provider == Provider::Amazon
                        && self.amazon_overlap(bundle, &plan.target.scope).await?)
                {
                    Decision::Skip
                } else {
                    Decision::Transfer(None)
                },
            );
        };
        self.check_catalog_source(std::slice::from_ref(&gap.jpeg))?;
        let jpeg = self.export(std::slice::from_ref(&gap.jpeg), "jpeg").await?;
        let [remote] = jpeg.assets.as_slice() else {
            return Err(STALE.into());
        };
        let [file] = jpeg.files.as_slice() else {
            return Err(STALE.into());
        };
        if remote.immich_stack != ImmichStackState::Unstacked
            || remote.immich_visibility != Some(suwop_repository::model::ImmichVisibility::Timeline)
            || file.resource.role != ResourceRole::Image
            || !bundle
                .files
                .iter()
                .any(|f| f.resource.role == ResourceRole::Image && f.signature == file.signature)
        {
            return Err(
                "既存のJPEGの原本一致とスタック状態を確認できないため、RAWは送信しません。".into(),
            );
        }
        Ok(Decision::Transfer(Some(gap.jpeg)))
    }
}
