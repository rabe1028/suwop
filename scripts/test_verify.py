"""Exercise evidence validity, failure output and bounded registry retries."""

import contextlib
import io
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import verify


class VerificationTests(unittest.TestCase):
    def setUp(self):
        # Hooks export Git-local variables; do not let those point at the real index.
        local_vars = verify.capture(
            ["git", "rev-parse", "--local-env-vars"], Path.cwd()
        ).splitlines()
        clean_env = {key: value for key, value in os.environ.items() if key not in local_vars}
        environment = patch.dict(os.environ, clean_env, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()
        self.git("init", "-q")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.invalid")
        (self.root / ".gitignore").write_text(".tools/\n")
        (self.root / "source").write_text("before")
        self.git("add", ".")
        self.git("-c", "core.hooksPath=/dev/null", "commit", "-qm", "fixture")

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.root, check=True, capture_output=True)  # noqa: S603, S607

    def run_check(self, script):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = verify.run_check(self.root, "test", [sys.executable, "-c", script])
        report = Path(json.loads(output.getvalue().splitlines()[0])["report"])
        return code, json.loads(report.read_text()), output.getvalue()

    def completed_run(self, mtime):
        code, report, _ = self.run_check("pass")
        self.assertEqual(code, 0)
        directory = Path(report["report"]).parent
        os.utime(directory, (mtime, mtime))
        return directory

    def prune(self, keep):
        result = subprocess.run(  # noqa: S603
            [sys.executable, verify.__file__, "prune", "--keep", str(keep)],
            cwd=self.root,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_prune_keeps_newest_runs(self):
        newest, oldest, middle = [self.completed_run(mtime) for mtime in (300, 100, 200)]
        self.prune(2)
        self.assertEqual(set(newest.parent.iterdir()), {newest, middle})
        self.assertFalse(oldest.exists())

    def test_ui_vrt_cancellation_grace_covers_two_worker_creation_and_cleanup(self):
        make_command = ["make", "vrt-ci-ui-2"]
        shell_command = ["bash", "scripts/vrt.sh", "--ci-lane", "ui-2"]
        for command in (make_command, [*make_command, "SUWOP_VRT_UI_WORKERS:=2"], shell_command):
            with self.subTest(command=command):
                self.assertEqual(verify.cleanup_grace(command), verify.PARALLEL_VRT_CLEANUP_GRACE)
        self.assertEqual(verify.cleanup_grace(["make", "vrt"]), verify.SINGLE_VRT_CLEANUP_GRACE)

    def test_prune_zero_removes_only_completed_owned_runs(self):
        completed = self.completed_run(100)
        running = self.completed_run(200)
        report = running / "result.json"
        report.write_text(json.dumps({**json.loads(report.read_text()), "status": "running"}))
        supplemented = self.completed_run(300)
        extra = supplemented / "foreign-evidence"
        extra.write_text("keep")
        foreign = completed.parent / "foreign-12345678"
        foreign.mkdir()
        for name in ("result.json", "output.log"):
            (foreign / name).write_bytes((completed / name).read_bytes())
        directory_link = completed.parent / "linked-12345678"
        directory_link.symlink_to(foreign, target_is_directory=True)

        self.prune(0)
        self.assertFalse(completed.exists())
        self.assertTrue((running / "output.log").is_file())
        self.assertEqual(extra.read_text(), "keep")
        self.assertTrue((foreign / "output.log").is_file())
        self.assertTrue(directory_link.is_symlink())

    def test_run_prunes_oldest_completed_run_at_default_limit(self):
        runs = [self.completed_run(mtime) for mtime in range(21)]
        self.assertEqual(set(runs[0].parent.iterdir()), set(runs[1:]))

    def test_large_success_log_is_preserved_but_not_printed(self):
        code, report, output = self.run_check("print('large log ' * 10000)")
        self.assertEqual(code, 0)
        self.assertEqual(report["status"], "passed")
        self.assertGreater(Path(report["log"]).stat().st_size, 90000)
        self.assertLess(len(output), 4000)

    def test_failure_retains_exit_code_and_bounded_tail(self):
        code, report, output = self.run_check("print('x' * 20000); raise SystemExit(7)")
        self.assertEqual(code, 7)
        self.assertEqual(report["status"], "failed")
        self.assertLess(len(output), 10000)

    def test_source_change_cannot_be_reported_as_success(self):
        code, report, _ = self.run_check(
            "from pathlib import Path; Path('source').write_text('after')"
        )
        self.assertEqual(code, 3)
        self.assertEqual(report["status"], "source_changed")

    def test_untracked_and_deleted_files_change_fingerprint(self):
        before = verify.fingerprint(self.root)
        (self.root / "new source").write_text("new")
        self.assertNotEqual(before, verify.fingerprint(self.root))
        (self.root / "new source").unlink()
        self.assertEqual(before, verify.fingerprint(self.root))
        (self.root / "source").unlink()
        self.assertNotEqual(before, verify.fingerprint(self.root))

    def test_missing_command_fails_with_evidence(self):
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(verify.run_check(self.root, "missing", ["/no/such/check"]), 127)

    def assert_cancelled(self, signum, ignore_child=False, ignore_descendant=False):
        artifacts = self.root / ".tools"
        artifacts.mkdir()
        descendant = artifacts / "descendant.py"
        descendant.write_text(
            "import os, signal, time\nfrom pathlib import Path\n"
            + ("signal.signal(signal.SIGTERM, signal.SIG_IGN)\n" if ignore_descendant else "")
            + "Path('.tools/descendant.pid').write_text(str(os.getpid()))\n"
            + "while True: time.sleep(1)\n"
        )
        worker = (
            "import os, signal, subprocess, sys, time\nfrom pathlib import Path\n"
            + ("signal.signal(signal.SIGTERM, signal.SIG_IGN)\n" if ignore_child else "")
            + "Path('.tools/child.pid').write_text(str(os.getpid()))\n"
            + "subprocess.Popen([sys.executable, '.tools/descendant.py'])\n"
            + "while True: time.sleep(1)\n"
        )
        with (artifacts / "wrapper.log").open("wb") as output:
            wrapper = subprocess.Popen(  # noqa: S603
                [
                    sys.executable,
                    verify.__file__,
                    "run",
                    "--label",
                    "signal",
                    "--",
                    sys.executable,
                    "-c",
                    worker,
                ],
                cwd=self.root,
                stdout=output,
                stderr=subprocess.STDOUT,
                start_new_session=True,
            )
            try:
                deadline = time.monotonic() + 10
                while not (artifacts / "descendant.pid").exists():
                    self.assertIsNone(wrapper.poll(), "wrapper exited before test setup")
                    self.assertLess(time.monotonic(), deadline, "child did not become ready")
                    time.sleep(0.02)
                wrapper.send_signal(signum)
                self.assertEqual(
                    wrapper.wait(timeout=10), 128 + signum, (artifacts / "wrapper.log").read_text()
                )
                report = json.loads(
                    next((artifacts / "verification").glob("*/result.json")).read_text()
                )
                self.assertEqual(report["status"], "cancelled")
                self.assertEqual(report["exit_code"], 128 + signum)
                self.assertEqual(report["termination_signal"], signum)
                for name in ("child", "descendant"):
                    pid = (artifacts / f"{name}.pid").read_text()
                    status = subprocess.run(  # noqa: S603
                        ["ps", "-o", "stat=", "-p", pid],  # noqa: S607
                        capture_output=True,
                        text=True,
                        check=False,
                    ).stdout.strip()
                    self.assertTrue(not status or status.startswith("Z"), f"{name} still running")
            finally:
                # A failing regression must not leak its own fixture processes.
                child_pid = artifacts / "child.pid"
                if child_pid.exists():
                    with contextlib.suppress(ProcessLookupError):
                        os.killpg(int(child_pid.read_text()), signal.SIGKILL)
                if wrapper.poll() is None:
                    wrapper.kill()
                wrapper.wait(timeout=5)

    def test_permission_error_is_ignored_only_for_an_exited_zombie_group(self):
        process = Mock(pid=123)
        process.poll.return_value = 0
        with (
            patch("verify.os.killpg", side_effect=PermissionError),
            patch("verify.subprocess.check_output", return_value="123 Z+\n456 S\n"),
        ):
            self.assertFalse(verify.signal_group(process, 0))
            self.assertFalse(verify.signal_group(process, signal.SIGKILL))
        with (
            patch("verify.os.killpg", side_effect=PermissionError),
            patch("verify.subprocess.check_output", return_value="123 S\n"),
            self.assertRaises(PermissionError),
        ):
            verify.signal_group(process, signal.SIGKILL)
        process.poll.return_value = None
        with patch("verify.os.killpg", side_effect=PermissionError):
            self.assertTrue(verify.signal_group(process, 0))
        with (
            patch("verify.os.killpg", side_effect=PermissionError),
            self.assertRaises(PermissionError),
        ):
            verify.signal_group(process, signal.SIGTERM)

    def test_group_probe_permission_error_keeps_bounded_wait_alive(self):
        process = unittest.mock.Mock(pid=123)
        process.poll.return_value = None
        with patch.object(verify.os, "killpg", side_effect=PermissionError):
            self.assertTrue(verify.signal_group(process, 0))

    def test_actual_group_signal_permission_error_is_not_suppressed(self):
        process = unittest.mock.Mock(pid=123)
        process.poll.return_value = None
        with (
            patch.object(verify.os, "killpg", side_effect=PermissionError),
            self.assertRaises(PermissionError),
        ):
            verify.signal_group(process, signal.SIGKILL)

    def test_sigterm_stops_the_check_group_and_finalizes_report(self):
        self.assert_cancelled(signal.SIGTERM)

    def test_sigint_stops_the_check_group_and_finalizes_report(self):
        self.assert_cancelled(signal.SIGINT)

    def test_sigterm_kills_stubborn_child_and_descendant_after_grace(self):
        self.assert_cancelled(signal.SIGTERM, ignore_child=True, ignore_descendant=True)

    def test_descendant_cannot_outlive_exited_group_leader(self):
        self.assert_cancelled(signal.SIGTERM, ignore_descendant=True)


class RegistryRetryTests(unittest.TestCase):
    def run_pull(self, failures, message):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            state = root / "count"
            mock = root / "compose"
            mock.write_text(
                '#!/bin/bash\nn=0\n[[ ! -f "$STATE" ]] || n=$(cat "$STATE")\n'
                'echo $((n+1)) > "$STATE"\n'
                'if [[ "$n" -lt "$FAILURES" ]]; then echo "$MESSAGE"; exit 9; fi\n'
            )
            mock.chmod(0o755)
            sleep = root / "sleep"
            sleep.write_text("#!/bin/bash\nexit 0\n")
            sleep.chmod(0o755)
            result = subprocess.run(  # noqa: S603
                ["bash", str(Path(__file__).with_name("pull-test-images.sh")), str(mock)],  # noqa: S607
                env={
                    **os.environ,
                    "STATE": str(state),
                    "FAILURES": str(failures),
                    "MESSAGE": message,
                    "PATH": str(root) + os.pathsep + os.environ["PATH"],
                },
                capture_output=True,
            )
            return result.returncode, int(state.read_text())

    def test_throttling_recovers_before_tests(self):
        self.assertEqual(self.run_pull(2, "toomanyrequests"), (0, 3))
        self.assertEqual(self.run_pull(4, "toomanyrequests"), (0, 5))

    def test_persistent_throttling_is_bounded(self):
        self.assertEqual(self.run_pull(10, "429 Too Many Requests"), (9, 5))

    def test_registry_retry_after_message_is_retried_with_the_existing_limit(self):
        message = "error from registry: retry-after: 1.29503ms, allowed: 44000/minute"
        microseconds = "error from registry: retry-after: 583.41µs, allowed: 44000/minute"
        with patch.dict(os.environ, {"LC_ALL": "C"}):
            self.assertEqual(self.run_pull(1, message), (0, 2))
            self.assertEqual(
                self.run_pull(1, f"Error response from daemon: {microseconds}"), (0, 2)
            )
            self.assertEqual(self.run_pull(10, message), (9, 5))
            self.assertEqual(
                self.run_pull(10, f"failed to parse manifest annotation: {message}"), (9, 1)
            )

    def test_ghcr_manifest_eof_recovers_before_tests(self):
        for prefix, method, image in (
            ("Error response from daemon: failed to resolve reference", "Head", "immich-server"),
            ("failed to copy: httpReadSeeker: failed open:", "Get", "postgres"),
        ):
            with self.subTest(method=method):
                manifest = f"https://ghcr.io/v2/immich-app/{image}/manifests/sha256:{'a' * 64}"
                message = f'{prefix} failed to do request: {method} "{manifest}": EOF'
                self.assertEqual(self.run_pull(1, message), (0, 2))

    def test_persistent_ghcr_manifest_eof_is_bounded(self):
        manifest = f"https://ghcr.io/v2/immich-app/postgres/manifests/sha256:{'a' * 64}"
        self.assertEqual(self.run_pull(10, f'failed to copy: Get "{manifest}": EOF'), (9, 5))

    def test_other_failures_are_not_retried(self):
        self.assertEqual(self.run_pull(10, "unauthorized"), (9, 1))
        manifest = f"https://ghcr.io/v2/immich-app/postgres/manifests/sha256:{'a' * 64}"
        for message in (
            f'Head "{manifest}": denied',
            f'Head "{manifest.replace("ghcr.io", "ghcr.io.example")}": EOF',
            'Get "https://ghcr.io/v2/immich-app/postgres/blobs/sha256:abcd": EOF',
            f'an earlier attempt: Head "{manifest}": EOF',
        ):
            with self.subTest(message=message):
                self.assertEqual(self.run_pull(10, message), (9, 1))

    def test_digest_digits_are_not_a_rate_limit(self):
        self.assertEqual(self.run_pull(10, "manifest sha256:ab429cd not found"), (9, 1))


class CISummaryTests(unittest.TestCase):
    def summary(self, status, conclusion, expected="a" * 40):
        data = {
            "headSha": "a" * 40,
            "status": status,
            "conclusion": conclusion,
            "jobs": [{"databaseId": 1, "name": "vrt", "status": status, "conclusion": conclusion}],
        }
        with (
            patch.object(verify, "capture", return_value=json.dumps(data)),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            return verify.ci_summary(Path.cwd(), "123", expected)

    def test_success_requires_completed_matching_head(self):
        self.assertEqual(self.summary("completed", "success"), 0)
        self.assertEqual(self.summary("completed", "success", "b" * 40), 3)

    def test_pending_failed_and_cancelled_are_not_success(self):
        self.assertEqual(self.summary("in_progress", ""), 2)
        self.assertEqual(self.summary("completed", "failure"), 1)
        self.assertEqual(self.summary("completed", "cancelled"), 1)


if __name__ == "__main__":
    unittest.main()
