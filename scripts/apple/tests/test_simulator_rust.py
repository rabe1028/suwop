import hashlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

from scripts.apple import simulator_rust as rust

REPO = "owner/suwop"
PRODUCER = "a" * 40
KEY = "b" * 64


class SimulatorRustReuseTests(unittest.TestCase):
    def test_restore_only_the_verified_compiler_input(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            framework = root / "source" / rust.RUST_FRAMEWORK
            for name in rust.FILES:
                path = framework / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(name)
            staged = root / "staged"
            rust.stage(framework, staged, PRODUCER, KEY)

            def archive(changed_slice=False, extra_file=False):
                output = io.BytesIO()
                with ZipFile(output, "w") as bundle:
                    for file in sorted(staged.rglob("*")):
                        if file.is_file():
                            content = file.read_bytes()
                            if changed_slice and file.name == "libsuwop_ffi.a":
                                content = bytes(len(content))
                            bundle.writestr(file.relative_to(staged).as_posix(), content)
                    if extra_file:
                        bundle.writestr("SuwopVRT.xctestrun", "old tests must not be reused")
                return output.getvalue()

            def metadata(raw):
                return {
                    "size_in_bytes": len(raw),
                    "digest": f"sha256:{hashlib.sha256(raw).hexdigest()}",
                }

            raw = archive()
            restored = root / "restored"
            rust.restore(raw, restored, PRODUCER, metadata(raw), KEY)
            self.assertEqual(rust.rust_digests(restored), rust.rust_digests(framework))
            for bad, expected, producer, key in (
                (raw, "artifact digest", PRODUCER, KEY),
                (raw, "compiler inputs differ", PRODUCER, "c" * 64),
                (raw, "compiler inputs differ", "c" * 40, KEY),
                (archive(changed_slice=True), "framework changed", PRODUCER, KEY),
                (archive(extra_file=True), "archive files", PRODUCER, KEY),
            ):
                rejected = root / "rejected"
                identity = metadata(bad)
                if expected == "artifact digest":
                    identity["digest"] = "wrong"
                with self.subTest(expected=expected), self.assertRaisesRegex(ValueError, expected):
                    rust.restore(bad, rejected, producer, identity, key)
                self.assertFalse(rejected.exists())

    def test_main_push_producer_must_be_the_simulator_job(self):
        run = {
            "id": 11,
            "run_attempt": 1,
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
            "name": f"{rust.ARTIFACT}-{PRODUCER}-1-{KEY}",
            "workflow_run": {"id": 11, "head_sha": PRODUCER, "head_branch": "main"},
        }
        job = {
            "name": "iOS test build",
            "run_id": 11,
            "run_attempt": 1,
            "head_sha": PRODUCER,
            "status": "completed",
            "conclusion": "success",
            "created_at": "2026-12-03T10:00:00Z",
            "started_at": "2026-12-03T10:00:04Z",
            "completed_at": "2026-12-03T10:07:15Z",
            "steps": [{"name": rust.PUBLICATION_STEP, "conclusion": "success"}],
        }

        def matching(run, job):
            def api(endpoint, **kwargs):
                if endpoint.endswith("branch=main&event=push&per_page=2"):
                    return {"workflow_runs": [run]}
                if endpoint.endswith("/runs/11/artifacts?per_page=100"):
                    return {"total_count": 1, "artifacts": [artifact]}
                if endpoint.endswith("/runs/11/jobs?filter=all&per_page=100"):
                    return {"total_count": 1, "jobs": [job]}
                return {"artifacts": []}

            with patch.object(rust.artifacts, "api", side_effect=api):
                return rust.artifacts.matching_artifact(
                    REPO,
                    KEY,
                    21,
                    artifact_prefix=rust.ARTIFACT,
                    job_name="iOS test build",
                    upload_step=rust.PUBLICATION_STEP,
                )

        self.assertEqual(matching(run, job), (PRODUCER, artifact))
        for bad_run, bad_job in (
            ({**run, "event": "pull_request"}, job),
            (run, {**job, "name": "Apple verify"}),
            (run, {**job, "steps": []}),
            (
                run,
                {
                    **job,
                    "steps": [
                        {"name": "Retain simulator Rust from main", "conclusion": "success"},
                        {"name": rust.PUBLICATION_STEP, "conclusion": "skipped"},
                    ],
                },
            ),
            (run, {**job, "conclusion": "cancelled"}),
        ):
            with self.assertRaisesRegex(ValueError, "No equivalent"):
                matching(bad_run, bad_job)
