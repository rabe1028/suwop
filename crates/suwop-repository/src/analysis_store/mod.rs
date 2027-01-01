//! Separately scheduled analysis workers and a rebuildable vector index.
mod engine;
mod inference;
mod inference_jobs;
mod insights;
mod jobs;
mod store;
mod worker;

pub use inference::InferenceAdmission;
pub use store::{Store, UNSUPPORTED_CATALOG_VERSION};
pub use worker::wake;

use sha2::{Digest, Sha256};
pub type Result<T> = std::result::Result<T, String>;
fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}
fn digest(value: impl AsRef<[u8]>) -> String {
    crate::model::hex(&Sha256::digest(value.as_ref()))
}
