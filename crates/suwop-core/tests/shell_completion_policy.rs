#![cfg(feature = "swift-schema")]

use serde_json::Value;
use std::{collections::BTreeSet, process::Command};

#[test]
fn exported_completion_policy_matches_existing_dispatch() -> Result<(), Box<dyn std::error::Error>>
{
    let output = Command::new(env!("CARGO_BIN_EXE_schema")).output()?;
    assert!(
        output.status.success(),
        "schema export failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let schema: Value = serde_json::from_slice(&output.stdout)?;
    let tags = schema["x-suwop-completion-effects"]
        .as_array()
        .ok_or("schema must export the completion policy")?;
    let actual = tags
        .iter()
        .map(Value::as_str)
        .collect::<Option<BTreeSet<_>>>()
        .ok_or("completion operation tags must be strings")?;
    let expected = BTreeSet::from([
        "appleEditClose",
        "appleTrashApply",
        "appleVisibilityApply",
        "cleanup",
        "drainCapturedPrivateMedia",
        "drainCapturedPrivateMediaBatch",
        "endOrdinaryLivePairRead",
        "persist",
        "persistIfCurrent",
        "readStateVersioned",
        "releaseImmichLockedImage",
        "releaseImmichLockedImages",
        "releaseImmichLockedLive",
        "releaseImmichLockedLives",
        "releaseImmichLockedVideo",
        "releaseImmichLockedVideos",
        "releaseImportStaging",
        "releaseOrdinaryLivePairImage",
        "releaseOrdinarySelectedImage",
        "releaseOrdinarySelectedImages",
        "releaseProtectedImage",
        "releaseProtectedImages",
        "removeAmazonCredential",
        "removeCredential",
        "retireImmichLockedVideoPending",
    ]);
    assert_eq!(actual, expected);
    assert_eq!(tags.len(), expected.len());
    Ok(())
}
