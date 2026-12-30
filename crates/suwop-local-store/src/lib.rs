//! Separately scheduled analysis workers and a rebuildable vector index.
mod analysis_store;
mod api;
mod engine;
mod inference;
mod inference_jobs;
mod insights;
mod jobs;
mod worker;

pub use analysis_store::Store;
pub use api::{Command, Request, dispatch};
pub use inference::InferenceAdmission;
pub use worker::wake;

use sha2::{Digest, Sha256};
pub type Result<T> = std::result::Result<T, String>;
fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}
fn digest(value: impl AsRef<[u8]>) -> String {
    suwop_catalog::model::hex(&Sha256::digest(value.as_ref()))
}
