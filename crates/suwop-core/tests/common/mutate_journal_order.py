"""Run with uv run --no-project python from the workspace root."""

import subprocess
from pathlib import Path

source = Path("crates/suwop-core/src/journal_store.rs")
original = source.read_bytes()
cases = {
    "Trash": "trash::explicit_trash_keeps_apple_copy_and_does_not_use_move_receipts",
    "AppleTrash": "apple_trash::normal_delete_is_independent_of_move_preserves_counterpart_and_other_records",
    "Import": "workflow::external_import::tests::lost_native_response_leaves_durable_uncertainty_without_a_second_creation",
    "Metadata": "metadata::native_metadata_changes_only_the_selected_field_and_preserves_transfer_history",
    "Live": "immich_visibility::live_placement::product_pair_lock_restore_has_durable_order_and_successful_model_adoption",
    "Closure": "immich_visibility::live_placement::inspect_then_keep_unstarted_never_upgrades_unknown_or_retries_provider",
    "Amazon": "amazon::uploaded_original_requires_saved_journal_and_round_trip_sha256",
    "ImmichVisibility": "immich_visibility::lock_unlock_cycle_updates_all_history_without_releasing_stale_scan",
    "Protection": "app_protection::successful_protection_preserves_canonical_sources_but_ordinary_operations_stay_blocked",
    "AppleVisibility": "apple_visibility::native_rejection_is_durable_and_does_not_authorize_unhide",
    "EditPaste": "edit_paste_workflow::batch_preflight_confirm_journal_save_and_verify_every_original",
    "PendingUpload": "workflow::move_reverifies_and_persists_before_deleting",
    "UploadIntent": "workflow::upload_intent_is_durable_before_post_and_can_reconcile_a_lost_created_id",
}


def run(mutated):
    result = subprocess.run(
        [
            "cargo",
            "test",
            "--locked",
            "-p",
            "suwop-core",
            "--all-features",
            "--no-fail-fast",
            "--lib",
            "--test",
            "suite",
            "--",
            "--exact",
            *cases.values(),
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    print(result.stdout, flush=True)
    assert (result.returncode != 0) == mutated
    for family, name in cases.items():
        expected = "FAILED" if mutated else "ok"
        assert result.stdout.count(f"test {name} ... {expected}") == 1, name
        if mutated:
            log = result.stdout.split(f"---- {name} stdout ----", 1)[1].split("---- ", 1)[0]
            assert f"missing committed {family} stage" in log, family


run(False)
mutant = original
for family, name in cases.items():
    condition = "!native" if family == "Closure" else "native"
    if family in ("Protection", "ImmichVisibility"):
        boundary = b"        let stages = c.persist_batch(changes)?;"
        condition = "changes.iter().any(|item|matches!(item,JournalChange::Stage(..)))"
    else:
        boundary = b"        let expected = self.get(r);"
    early = (
        f"        if {condition} && R::FAMILY == suwop_repository::journal::JournalFamily::{family}"
        f' && std::thread::current().name() == Some("{name}") {{ return Ok(()); }}\n'
    ).encode()
    assert mutant.count(boundary) == 1
    mutant = mutant.replace(boundary, early + boundary)
    assert mutant.count(early) == 1
try:
    assert source.read_bytes() == original
    source.write_bytes(mutant)
    assert source.read_bytes() == mutant
    run(True)
finally:
    if source.read_bytes() != mutant:
        raise RuntimeError("Concurrent journal edit, refusing to overwrite")
    source.write_bytes(original)
    assert source.read_bytes() == original
