//! Local metadata transactions and a separately scheduled, rebuildable vector index.
mod api;
mod catalog;
#[cfg(feature = "test-support")]
mod catalog_assets;
#[cfg(feature = "test-support")]
mod catalog_rows;
mod engine;
mod inference;
mod inference_jobs;
mod jobs;
#[cfg(feature = "test-support")]
mod presence;
#[cfg(all(test, feature = "test-support"))]
mod save_measurement;
mod worker;

pub use api::{Command, Request, dispatch};
pub use catalog::Store;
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
