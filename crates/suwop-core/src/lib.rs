pub mod albums;
pub mod amazon;
pub mod analysis;
pub mod app;
pub mod apple_visibility;
pub mod apple_write;
pub mod browser;
pub mod connections;
pub mod domain;
pub mod editing;
pub mod external_import;
pub mod immich;
pub use suwop_domain::inference;
#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/support/legacy_fixture.rs"]
mod legacy_fixture;
pub mod media;
pub mod metadata;
#[cfg(any(test, feature = "test-support"))]
pub mod presentation;
pub mod privacy;
pub mod protection;
pub mod query;
mod search;
pub mod session;
pub mod sharing;
pub mod staged_image;
pub use suwop_domain::tokenizer;
pub use suwop_domain::transfer_lifecycle;
mod transfer_presentation;
pub mod transport;
pub mod trash;
pub mod workflow;

mod provider;

pub mod immich_locked;

pub mod immich_visibility;

pub mod immich_archive;

pub mod ordinary_selected;

pub mod immich_live_resources;

mod private_media_capture;

mod private_media_cleanup;

pub mod display_catalog;

pub mod immich_live_writes;

pub mod organization;

pub mod gallery_selection;
pub mod organization_people;

pub mod journal_records;
mod journal_store;
pub mod local_store;
#[cfg(feature = "test-support")]
pub mod synthetic;
