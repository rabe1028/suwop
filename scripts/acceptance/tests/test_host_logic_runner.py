"""Check that the native host test launcher cannot pass an incomplete inventory."""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

LAUNCHER = Path(__file__).parents[1] / "run-host-logic-tests.sh"
INVENTORY = """\
-[CoreTests testExisting]
-[OrdinaryLivePairPlaybackJoinTests testJoin]
-[PrivateVideoRenewalCancellationTests testCancel]
-[PrivateVideoRenewalOrderingTests testRenew]
-[PrivateVideoRenewalQuiescenceTests testDrain]
-[PrivateVideoRenewalTests testHeldActualHashWorkerSurvivesOldDeadlineUsingSameFile]
-[PrivateVideoRenewalTests testHeldHiddenPreparationSurvivesOldDeadlineWithoutEarlyAccess]
"""
SANDBOX = """\
#!/bin/sh
set -eu
test "$1" = -f
test -f "$2"
test "$HOST_TEST_SCENARIO" != sandbox-denied
shift 2
exec "$@"
"""
DRIVER = """\
#!/usr/bin/env bash
set -euo pipefail
if [[ $1 == --sdk ]]; then
    if [[ $3 == --show-sdk-platform-path ]]; then
        printf '/fake/MacOSX.platform\\n'
        exit 0
    fi
    while [[ $1 != -o ]]; do shift; done
    cp "$HOST_TEST_INVENTORY" "$2"
    exit 0
fi
test "$SUWOP_HOST_FIXTURES_SANDBOXED" = 1
test -d "$SUWOP_HOST_FIXTURE_ROOT"
IFS=, read -ra ids <<< "$3"
renewal_group=0
for id in "${ids[@]}"; do
    class="${id%/*}"
    method="${id#*/}"
    if [[ $method == testRenew ]]; then
        renewal_group=1
        case "$HOST_TEST_SCENARIO" in
            failed) exit 1 ;;
            skipped) continue ;;
        esac
    fi
    message="Test Case '-[SuwopHostLogicTests.$class $method]' passed (0.001 seconds)."
    printf '%s\\n' "$message"
    if [[ $HOST_TEST_SCENARIO == repeated && $method == testRenew ]]; then
        printf '%s\\n' "$message"
    fi
done
if [[ $renewal_group == 1 && $HOST_TEST_SCENARIO == no-suite-summary ]]; then
    exit 0
fi
count="${#ids[@]}"
if [[ $renewal_group == 1 && $HOST_TEST_SCENARIO == bad-suite-summary ]]; then
    count=$((count + 1))
fi
printf "Test Suite 'Selected tests' passed at 2026-01-01 00:00:00.000.\\n"
printf '\\t Executed %s tests, with 0 failures (0 unexpected) in 0.003 seconds\\n' "$count"
"""


class HostLogicRunnerTests(unittest.TestCase):
    def launch(self, inventory=INVENTORY, scenario="passing", rerun=False):
        with tempfile.TemporaryDirectory(prefix="host-logic-runner-") as temporary:
            root = Path(temporary)
            products = root / "Test Products"
            (products / "SuwopHostLogicTests.xctest").mkdir(parents=True)
            results = root / "Test Results"
            results.mkdir()
            driver = root / "xcrun"
            driver.write_text(DRIVER)
            driver.chmod(0o755)
            sandbox = root / "sandbox-exec"
            sandbox.write_text(SANDBOX)
            sandbox.chmod(0o755)
            discovery = root / "discovery"
            discovery.write_text(
                "#!/bin/sh\ncat <<'TEST_INVENTORY'\n" + inventory + "TEST_INVENTORY\n"
            )
            discovery.chmod(0o755)
            command = ["/bin/bash", str(LAUNCHER), str(products), str(results)]
            environment = {
                **os.environ,
                "PATH": f"{root}{os.pathsep}{os.environ['PATH']}",
                "HOST_TEST_INVENTORY": str(discovery),
                "HOST_TEST_SCENARIO": scenario,
            }
            run = subprocess.run(  # noqa: S603 - run the repository launcher with a local fixture
                command, env=environment, capture_output=True, text=True, check=False
            )
            if rerun:
                self.assertEqual(run.returncode, 0, run.stderr)
                run = subprocess.run(  # noqa: S603 - same local fixture and result directory
                    command, env=environment, capture_output=True, text=True, check=False
                )
            passed = results / "tests.ids"
            return run, passed.read_text().splitlines() if passed.exists() else []

    def test_passes_the_exact_native_inventory(self):
        run, passed = self.launch()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(
            passed,
            [
                "CoreTests/testExisting",
                "OrdinaryLivePairPlaybackJoinTests/testJoin",
                "PrivateVideoRenewalCancellationTests/testCancel",
                "PrivateVideoRenewalOrderingTests/testRenew",
                "PrivateVideoRenewalQuiescenceTests/testDrain",
                "PrivateVideoRenewalTests/testHeldActualHashWorkerSurvivesOldDeadlineUsingSameFile",
                "PrivateVideoRenewalTests/testHeldHiddenPreparationSurvivesOldDeadlineWithoutEarlyAccess",
            ],
        )

    def test_rejects_empty_duplicate_or_unrecognized_inventory(self):
        for inventory in (
            "",
            INVENTORY + "-[CoreTests testExisting]\n",
            INVENTORY + "unrecognized\n",
        ):
            with self.subTest(inventory=inventory):
                run, passed = self.launch(inventory=inventory)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("inventory is empty, unrecognized or contains duplicates", run.stderr)
                self.assertEqual(passed, [])

    def test_rejects_missing_quiescence_suite_even_with_ordering_tests(self):
        inventory = INVENTORY.replace("-[PrivateVideoRenewalQuiescenceTests testDrain]\n", "")
        run, passed = self.launch(inventory=inventory)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("suite PrivateVideoRenewalQuiescenceTests is missing", run.stderr)
        self.assertEqual(passed, [])

    def test_rejects_sandbox_startup_failure(self):
        run, passed = self.launch(scenario="sandbox-denied")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("Could not load the native test inventory", run.stderr)
        self.assertEqual(passed, [])

    def test_rejects_a_previously_used_result_directory(self):
        run, _ = self.launch(rerun=True)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("Use a fresh directory", run.stderr)

    def test_worker_deadline_ends_unresponsive_process_group(self):
        job = "import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); time.sleep(30)"
        run = subprocess.run(  # noqa: S603 - run the worker with a finite local fixture
            [
                sys.executable,
                "-m",
                "scripts.acceptance.host_logic_worker",
                "0.1",
                sys.executable,
                "-c",
                job,
            ],
            cwd=LAUNCHER.parents[2],
            capture_output=True,
            text=True,
            timeout=5,
            check=False,
        )
        self.assertEqual(run.returncode, 124, run.stderr)
        self.assertIn("exceeded its 0.1-second deadline", run.stderr)

    def test_rejects_failed_skipped_or_repeated_test(self):
        for scenario in ("failed", "skipped", "repeated"):
            with self.subTest(scenario=scenario):
                run, passed = self.launch(scenario=scenario)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("video-renewal", run.stderr)
                self.assertEqual(passed, [])

    def test_rejects_missing_or_wrong_suite_summary_with_exact_passed_ids(self):
        for scenario in ("no-suite-summary", "bad-suite-summary"):
            with self.subTest(scenario=scenario):
                run, passed = self.launch(scenario=scenario)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("video-renewal did not finish its XCTest suite", run.stderr)
                self.assertEqual(passed, [])
