import io
import json
import runpy
import signal
import tempfile
import unittest
from concurrent.futures import Future
from pathlib import Path
from unittest.mock import MagicMock, Mock, patch

WORKERS = Path(__file__).parents[1] / "immich_integration_workers.py"


class ImmichWorkerTests(unittest.TestCase):
    def test_setup_failures_do_not_use_test_timeout_classifier(self):
        classify = runpy.run_path(str(WORKERS))["worker_failure_details"]
        log = (
            "Suwop Immich stage: compose-config\n"
            "  capture(command, text=True, timeout=4)\n"
            "subprocess.CalledProcessError: Command ['docker', 'ps'] "
            "returned non-zero exit status 1.\n"
        )
        self.assertEqual(
            classify("compose-config", log, "suwop-test"),
            {"setup_reasons": ["docker-inventory-unavailable"]},
        )

    def test_reports_only_status_codes_from_fixture_http_errors(self):
        classify = runpy.run_path(str(WORKERS))["worker_failure_details"]
        log = (
            "Suwop Immich stage: compose-config\n"
            "setup timeout budget is 4 seconds\n"
            "Suwop Immich stage: test-run\n"
            'Error: "fixture HTTP GET /assets/private-test-route: 503"\n'
            'Error: "asset detail HTTP 403"\n'
        )
        details = classify("test-run", log, "suwop-test")
        self.assertEqual(details["test_http_statuses"], ["403", "503"])
        self.assertEqual(details["reasons"], [])
        self.assertNotIn("private-test-route", json.dumps(details))

    def test_reports_both_worker_failures(self):
        verify_results = runpy.run_path(str(WORKERS))["verify_worker_results"]
        test_failure = ValueError("Worker 1 exited 1 during test-run")
        cleanup_failure = ValueError("Worker 2 cleanup timed out for suwop-test-12345678-2")
        futures = [Future(), Future()]
        for future, error in zip(futures, (test_failure, cleanup_failure), strict=True):
            future.set_exception(error)

        with self.assertRaises(ExceptionGroup) as caught:
            verify_results(futures, [])
        self.assertEqual(caught.exception.exceptions, (test_failure, cleanup_failure))

        with (
            patch("sys.stdout", io.StringIO()) as output,
            self.assertRaises(SystemExit) as interrupted,
        ):
            verify_results(futures, [signal.SIGTERM])
        self.assertEqual(interrupted.exception.code, 143)
        self.assertEqual(output.getvalue().splitlines(), [str(test_failure), str(cleanup_failure)])

    def test_compile_failure_cancels_the_image_pull(self):
        prepare = runpy.run_path(str(WORKERS))["pull_images_while_preparing"]
        namespace = prepare.__wrapped__.__globals__
        process = MagicMock()
        pull = process.__enter__.return_value
        start = Mock(return_value=process)
        wait = Mock()

        with (
            patch.object(namespace["subprocess"], "Popen", start),
            patch.dict(namespace, wait_check=wait),
            self.assertRaisesRegex(ValueError, "test compilation failed"),
            prepare({}, []),
        ):
            start.assert_called_once()
            wait.assert_not_called()
            raise ValueError("test compilation failed")

        wait.assert_called_once_with(pull, [signal.SIGTERM], grace_seconds=1.5)

    def test_local_preparation_finishes_before_the_pull_status_is_checked(self):
        prepare = runpy.run_path(str(WORKERS))["pull_images_while_preparing"]
        namespace = prepare.__wrapped__.__globals__
        start = MagicMock()
        pull = start.return_value.__enter__.return_value
        wait = Mock(return_value=1)

        with (
            patch.object(namespace["subprocess"], "Popen", start),
            patch.dict(namespace, wait_check=wait),
            self.assertRaisesRegex(ValueError, "Could not obtain the pinned Immich images"),
            prepare({}, []),
        ):
            start.assert_called_once()
            wait.assert_not_called()

        wait.assert_called_once_with(pull, [], grace_seconds=1.5)

    def test_cleanup_uses_ownership_even_if_the_log_cannot_be_read(self):
        project = "suwop-test-12345678-1"
        for claimed, teardown_result in (
            (False, "verified-empty"),
            (True, "verified-empty"),
            (True, "cleanup-timeout"),
        ):
            with (
                self.subTest(claimed=claimed, result=teardown_result),
                tempfile.TemporaryDirectory() as directory,
            ):
                root = Path(directory)
                scripts = root / "scripts/immich"
                scripts.mkdir(parents=True)
                (scripts / "immich-integration-test.sh").write_text(
                    ': > "$SUWOP_IMMICH_WORKER_OWNERSHIP"\n' if claimed else "exit 1\n"
                )
                worker = runpy.run_path(str(WORKERS))["worker"]
                teardown = Mock(return_value=teardown_result)
                error = (
                    "Could not preserve"
                    if teardown_result == "verified-empty"
                    else f"finish teardown of {project}"
                )
                with (
                    patch.dict(
                        worker.__globals__,
                        ROOT=root,
                        stream_worker_output=Mock(return_value=("compose-config", False)),
                        worker_cleanup=teardown,
                    ),
                    self.assertRaisesRegex(ValueError, error),
                ):
                    worker(
                        1,
                        set(),
                        set(),
                        Path("/bin/false"),
                        {"IMMICH_TEST_PROJECT": "suwop-test-12345678"},
                        root,
                        root,
                        [],
                    )
                self.assertEqual(teardown.call_count, int(claimed))
                receipt = json.loads((root / "worker-1" / "worker-result.json").read_text())
                self.assertEqual(receipt["project"], project)
                self.assertEqual(receipt["cleanup"], teardown_result if claimed else "not-started")
                if teardown_result == "cleanup-timeout":
                    self.assertEqual(
                        receipt["cleanup_command"][1], f"IMMICH_TEST_PROJECT={project}"
                    )
                    self.assertEqual(receipt["cleanup_command"][-1], "--cleanup-worker")
                else:
                    self.assertNotIn("cleanup_command", receipt)
