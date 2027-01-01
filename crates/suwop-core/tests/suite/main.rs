//! Offline integration tests share one binary: each former `tests/*.rs` file
//! is a module here, so the library and its generics are linked once.
//! `immich_live` stays a separate target because it needs a live server.

mod albums;
mod albums_contract;
mod amazon;
mod app_protection;
mod apple_trash;
mod apple_visibility;
mod browser;
mod browser_dates;
mod browser_live;
mod common;
mod connections;
mod current_media;
mod current_render_plan;
mod current_sharing;
mod display_catalog;
mod domain;
mod edit_clipboard;
mod edit_paste_workflow;
mod editing;
mod editing_apple;
mod editing_color;
mod editing_workflow;
mod favorites;
#[path = "../common/mod.rs"]
mod fixtures;
mod immich_archive;
mod immich_contract;
mod immich_locked;
mod immich_visibility;
mod media;
mod metadata;
mod move_metadata;
mod preview;
mod privacy;
mod reversion;
mod sharing;
mod transfer_lifecycle;
mod trash;
mod trash_content;
mod upload_dates;
mod workflow;

#[cfg(feature = "test-support")]
mod catalog_fences;
mod collection_contract;
mod collections;
#[cfg(feature = "test-support")]
#[path = "../common/library.rs"]
mod library;
#[cfg(feature = "test-support")]
mod organization_groups;
#[cfg(feature = "test-support")]
mod people;
#[cfg(feature = "test-support")]
mod photo_conditions;
#[cfg(feature = "test-support")]
mod photo_details;
#[cfg(feature = "test-support")]
mod photo_facts;
#[cfg(feature = "test-support")]
mod queries;
#[cfg(feature = "test-support")]
mod search;
#[cfg(feature = "test-support")]
mod search_facts;
#[cfg(feature = "test-support")]
mod suggestions;
