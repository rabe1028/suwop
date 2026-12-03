import hashlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

import apple_slices
import restore_apple_slices as restore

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
            "workflow_run": {"id": 11, "head_sha": PRODUCER, "head_branch": "main"},
        }
        expired = {**run, "id": 10, "status": "completed", "updated_at": "2000-01-01T00:00:00Z"}
        entries = {"workflow_runs": [{**run, "head_branch": "feature"}, expired, run]}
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
                {"name": "Retain the revision-bound release slices", "conclusion": "success"}
            ],
        }
        carried = {**job, "run_attempt": 2, "created_at": "2026-12-03T11:40:00Z"}
        artifacts = {"total_count": 1, "artifacts": [artifact]}
        jobs = {"total_count": 2, "jobs": [job, carried]}
        with patch.object(restore, "api", side_effect=[entries, artifacts, jobs]) as api:
            self.assertEqual(restore.matching_artifact(REPO, KEY, 21), (PRODUCER, artifact))
            self.assertIn("/runs/11/jobs?filter=all", api.call_args.args[0])
        recent_reuse_runs = [{**run, "id": run_id} for run_id in range(100, 130)]
        with patch.object(
            restore,
            "api",
            side_effect=[
                {"workflow_runs": recent_reuse_runs},
                *[{"total_count": 0, "artifacts": []} for _ in recent_reuse_runs],
                {"workflow_runs": [{**run, "status": "in_progress"}]},
                artifacts,
                jobs,
            ],
        ) as api:
            self.assertEqual(restore.matching_artifact(REPO, KEY, 21), (PRODUCER, artifact))
            self.assertIn("per_page=30&page=2", api.call_args_list[-3].args[0])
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
                patch.object(restore, "api", side_effect=[entries, artifact_page, job_page]),
                self.assertRaisesRegex(ValueError, "No equivalent"),
            ):
                restore.matching_artifact(REPO, KEY, 21)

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
