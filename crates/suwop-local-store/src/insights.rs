//! Hands photos to on-device analysis and keeps its findings.
use crate::{Result, Store, error};
use suwop_catalog::Catalog;
use suwop_core::analysis::{
    InsightKind, InsightPage, InsightProgress, InsightReceipt, InsightResult,
};

impl Store {
    fn insights(&self) -> Result<&Catalog> {
        self.catalog
            .as_deref()
            .ok_or_else(|| "Analysis requires a catalog".into())
    }
    pub fn pending_insights(
        &self,
        kind: InsightKind,
        version: u32,
        after: Option<i64>,
        limit: u32,
    ) -> Result<InsightPage> {
        self.insights()?
            .read(|tx| tx.pending_insights(kind, version, after, limit))
            .map_err(error)
    }
    pub fn submit_insights(
        &self,
        version: u32,
        results: Vec<InsightResult>,
    ) -> Result<InsightReceipt> {
        self.insights()?
            .write(|tx| tx.submit_insights(version, results))
            .map(|committed| committed.value)
            .map_err(error)
    }
    pub fn insight_progress(&self, kind: InsightKind, version: u32) -> Result<InsightProgress> {
        self.insights()?
            .read(|tx| tx.insight_progress(kind, version))
            .map_err(error)
    }
    pub fn retry_failed_insights(&self, kind: InsightKind) -> Result<u32> {
        self.insights()?
            .write(|tx| tx.retry_failed_insights(kind))
            .map(|committed| committed.value)
            .map_err(error)
    }
}
