import hashlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

from scripts.apple import apple_slices
from scripts.apple import restore_apple_slices as restore

REPO = "owner/suwop"
PRODUCER = "a" * 40
CHECKOUT = "b" * 40
KEY = "c" * 64
SDK = "d" * 64


class RestoreReleaseSlicesTests(unittest.TestCase):
    def test_lookup_requires_the_exact_main_job_and_attempt(self):
        run = {
            "id": 11,
            "run_attempt": 2,
            "head_sha": PRODUCER,
            "head_branch": "main",
            "event": "push",
            "path": ".github/workflows/ci.yml",
            "head_repository": {"full_name": REPO},
        }
        artifact = {
            "id": 12,
            "expired": False,
            "size_in_bytes": 100,
            "name": f"apple-release-slices-{PRODUCER}-1-{KEY}",
            "created_at": "2026-12-03T11:06:53Z",
            "updated_at": "2026-12-03T11:06:53Z",
            "workflow_run": {"id": 11, "head_sha": PRODUCER, "head_branch": "main"},
        }
        hints = {
            "artifacts": [
                {
                    **artifact,
                    "workflow_run": {**artifact["workflow_run"], "head_branch": "feature"},
                },
                {**artifact, "expired": True},
                artifact,
            ]
        }
        job = {
            "name": "Apple verify",
            "run_id": 11,
            "run_attempt": 1,
            "head_sha": PRODUCER,
            "status": "completed",
            "conclusion": "success",
            "created_at": "2026-12-03T11:00:00Z",
            "started_at": "2026-12-03T11:00:04Z",
            "completed_at": "2026-12-03T11:07:15Z",
            "steps": [
                {
                    "name": "Retain the revision-bound release slices",
                    "conclusion": "success",
                    "started_at": "2026-12-03T11:06:46Z",
                    "completed_at": "2026-12-03T11:06:53Z",
                },
            ],
        }
        carried = {**job, "run_attempt": 2, "created_at": "2026-12-03T11:40:00Z"}
        artifacts = {"total_count": 1, "artifacts": [artifact]}
        jobs = {"total_count": 2, "jobs": [job, carried]}
        recent_empty = {"workflow_runs": []}
        with patch.object(
            restore, "api", side_effect=[recent_empty, hints, run, artifacts, jobs]
        ) as api:
            self.assertEqual(restore.matching_artifact(REPO, KEY, 21), (PRODUCER, artifact))
            self.assertIn("/runs/11/jobs?filter=all", api.call_args.args[0])
        current_and_previous = {"workflow_runs": [{**run, "id": 21}, run]}
        with patch.object(
            restore, "api", side_effect=[current_and_previous, artifacts, jobs]
        ) as api:
            self.assertEqual(restore.matching_artifact(REPO, KEY, 21), (PRODUCER, artifact))
            self.assertEqual(api.call_count, 3)
            self.assertIn("/runs/11/artifacts?per_page=100", api.call_args_list[1].args[0])
        reused_and_producer = {"workflow_runs": [{**run, "id": 20}, run]}
        with patch.object(
            restore,
            "api",
            side_effect=[reused_and_producer, {"total_count": 0, "artifacts": []}, artifacts, jobs],
        ) as api:
            self.assertEqual(restore.matching_artifact(REPO, KEY, 21), (PRODUCER, artifact))
            self.assertEqual(api.call_count, 4)
            self.assertIn("/runs/11/artifacts?per_page=100", api.call_args_list[2].args[0])
        unrelated = {**artifact, "name": "unrelated"}
        with patch.object(
            restore,
            "api",
            side_effect=[
                recent_empty,
                {"artifacts": [unrelated] * 100},
                hints,
                {**run, "status": "in_progress"},
                artifacts,
                jobs,
            ],
        ) as api:
            self.assertEqual(restore.matching_artifact(REPO, KEY, 21), (PRODUCER, artifact))
            self.assertEqual(api.call_count, 6)
            self.assertIn("/artifacts?per_page=100&page=2", api.call_args_list[2].args[0])
        failed = {
            **job,
            "run_attempt": 2,
            "conclusion": "failure",
            "created_at": "2026-12-03T11:40:00Z",
            "started_at": "2026-12-03T11:40:01Z",
            "completed_at": "2026-12-03T11:41:19Z",
        }
        for artifact_page, job_page in (
            (artifacts, {"total_count": 2, "jobs": [job, failed]}),
            (artifacts, {"total_count": 101, "jobs": [job]}),
            ({"total_count": 101, "artifacts": [artifact]}, jobs),
        ):
            with (
                self.subTest(artifact_page=artifact_page, job_page=job_page),
                patch.object(
                    restore, "api", side_effect=[recent_empty, hints, run, artifact_page, job_page]
                ),
                self.assertRaisesRegex(ValueError, "No equivalent"),
            ):
                restore.matching_artifact(REPO, KEY, 21)
        skewed = {**artifact, "updated_at": "2026-12-03T11:07:00Z"}
        with patch.object(
            restore,
            "api",
            side_effect=[current_and_previous, {"total_count": 1, "artifacts": [skewed]}, jobs],
        ):
            self.assertEqual(restore.matching_artifact(REPO, KEY, 21), (PRODUCER, skewed))
        for untrusted in (
            {**run, "event": "pull_request"},
            {**run, "path": ".github/workflows/pilot.yml"},
            {**run, "head_sha": CHECKOUT},
            {**run, "head_repository": {"full_name": "fork/suwop"}},
        ):
            with (
                self.subTest(run=untrusted),
                patch.object(restore, "api", side_effect=[recent_empty, hints, untrusted]) as api,
                self.assertRaisesRegex(ValueError, "No equivalent"),
            ):
                restore.matching_artifact(REPO, KEY, 21)
                self.assertEqual(api.call_count, 3)

    def test_cold_discovery_does_not_page_through_retained_unrelated_artifacts(self):
        with (
            patch.object(
                restore,
                "api",
                side_effect=[
                    {"workflow_runs": []},
                    *[{"artifacts": [{"name": "unrelated"}] * 100}] * restore.MAX_DISCOVERY_PAGES,
                ],
            ) as api,
            self.assertRaisesRegex(ValueError, "No equivalent"),
        ):
            restore.matching_artifact(REPO, KEY, 21)
        self.assertEqual(api.call_count, 1 + restore.MAX_DISCOVERY_PAGES)
        self.assertIn(
            f"/artifacts?per_page=100&page={restore.MAX_DISCOVERY_PAGES}", api.call_args.args[0]
        )

    def test_restore_keeps_provenance_and_rejects_unsafe_or_corrupt_archives(self):
        with tempfile.TemporaryDirectory() as directory:
            destination = Path(directory) / "RustSlices"
            entries = {}
            digests = {}
            for target in apple_slices.TARGETS:
                data = target.encode()
                digests[target] = hashlib.sha256(data).hexdigest()
                entries[f"{target}/libsuwop_ffi.a"] = data
                entries[f"{target}/manifest.json"] = json.dumps(
                    {
                        "revision": PRODUCER,
                        "target": target,
                        "sha256": digests[target],
                    },
                ).encode()
            entries[apple_slices.BUILD_RECEIPT] = json.dumps(
                {"producer": PRODUCER, "inputs": KEY, "slices": digests}
            ).encode()

            for extra in (
                {"../outside": b"unknown"},
                {f"{apple_slices.TARGETS[0]}/libsuwop_ffi.a": b"changed"},
                {},
            ):
                buffer = io.BytesIO()
                with ZipFile(buffer, "w") as archive:
                    for name, value in (entries | extra).items():
                        archive.writestr(name, value)
                raw = buffer.getvalue()
                metadata = {
                    "size_in_bytes": len(raw),
                    "digest": f"sha256:{hashlib.sha256(raw).hexdigest()}",
                }
                with patch.object(apple_slices, "build_key", return_value=KEY):
                    if extra:
                        with self.assertRaises(ValueError):
                            restore.restore_archive(
                                raw, destination, PRODUCER, metadata, CHECKOUT, SDK
                            )
                        self.assertFalse(destination.exists())
                    else:
                        restore.restore_archive(raw, destination, PRODUCER, metadata, CHECKOUT, SDK)
                        apple_slices.verify(destination, PRODUCER)
                        self.assertFalse((destination.parent / "outside").exists())


if __name__ == "__main__":
    unittest.main()
