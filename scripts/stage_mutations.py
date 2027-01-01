"""Run with uv run --no-project python scripts/stage_mutations.py from the checkout root."""

import subprocess
import sys
from pathlib import Path

CORE = Path("crates/suwop-core/src")
STORE = CORE / "journal_store.rs"
STAGE = Path("crates/suwop-repository/src/stage.rs")
JOURNALS = {
    "Metadata": "native_metadata_changes_only_the_selected_field_and_preserves_transfer_history",
    "Amazon": "uploaded_original_requires_saved_journal_and_round_trip_sha256",
    "UploadIntent": "upload_intent_is_durable_before_post_and_can_reconcile_a_lost_created_id",
    "PendingUpload": "move_reverifies_and_persists_before_deleting",
    "Trash": "explicit_trash_keeps_apple_copy_and_does_not_use_move_receipts",
    "AppleTrash": "normal_delete_is_independent_of_move_preserves_counterpart_and_other_records",
    "AppleVisibility": "known_hidden_record_unhides_with_new_uuid_but_missing_ids_never_write",
    "ImmichVisibility": "durable_unknown_precedes_one_write_and_anonymous_history",
    "Protection": "successful_protection_preserves_canonical_sources_"
    "but_ordinary_operations_stay_blocked",
    "EditPaste": "batch_preflight_confirm_journal_save_and_verify_every_original",
    "Live": "product_pair_lock_restore_has_durable_order_and_successful_model_adoption",
    "Import": "lost_native_response_leaves_durable_uncertainty_without_a_second_creation",
}


def mutations():
    for family, test in JOURNALS.items():
        batch = family in {"Protection", "ImmichVisibility"}
        old = "let stages = c.persist_batch(changes)?;" if batch else "let rev = if native {"
        guard = (
            "changes.iter().any(|c| matches!(c, JournalChange::Stage(..)))" if batch else "native"
        )
        yield (
            family,
            test,
            STORE,
            old,
            (
                f"if {guard} && R::FAMILY == suwop_repository::journal::JournalFamily::{family} "
                "{ return Ok(()); } " + old
            ),
        )
    for phase, test in [
        ("Copying", "copy_then_complete_move_is_rejected_without_any_delete"),
        ("DeletingSource", "move_reverifies_and_persists_before_deleting"),
    ]:
        old = "tx.save_receipt(r, expected, Some(a))"
        yield (
            phase,
            test,
            STAGE,
            old,
            (
                f"if r.phase == crate::model::TransferPhase::{phase} "
                f"{{ Ok(expected.unwrap_or(0) + 1) }} else {{ {old} }}"
            ),
        )
    yield (
        "check_deletion",
        "recovery_revokes_the_live_deletion_attempt",
        CORE / "provider.rs",
        """        .and_then(|()| {
            io.catalog
                .read(|tx| stage.check_deletion(tx, attempt.receipt()))
                .map_err(|_| crate::session::STORAGE_ERROR.to_owned())
        })""",
        "",
    )


def run(args, **options):
    return subprocess.run(args, **options)  # noqa: S603


def main():
    cases = list(mutations())
    cmd = ["cargo", "nextest", "run", "--locked", "-p", "suwop-core", "--color", "never"]
    run([*cmd, "-E", " | ".join(f"test({case[1]})" for case in cases)], check=True)
    survived = []
    for family, test, path, old, new in cases:
        clean = ["git", "diff", "--quiet", "--", path]
        run(clean, check=True)
        s = path.read_text()
        assert s.count(old) == 1, family  # noqa: S101
        target = ["--lib"] if family == "Import" else ["--test", "suite"]
        try:
            path.write_text(s.replace(old, new))
            result = run([*cmd, *target, "-E", f"test({test})"], capture_output=True, text=True)
        finally:
            path.write_text(s)
            run(clean, check=True)
        output = result.stdout + result.stderr
        print(output, file=sys.stderr)
        if result.returncode == 0:
            survived.append(family)
        elif result.returncode != 100 or not any(
            line.strip().startswith("FAIL ") and line.endswith("::" + test)
            for line in output.splitlines()
        ):
            raise SystemExit(f"{family}: nextest error")
        print(f"{family} | {test} | {'survived' if family in survived else 'killed'}", flush=True)
    return bool(survived)


if __name__ == "__main__":
    sys.exit(main())
