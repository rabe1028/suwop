"""Exercise the compare failure and EXIT paths without building or using a simulator."""

import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from contextlib import suppress
from pathlib import Path
from unittest.mock import patch

import vrt
import vrt_lanes as lanes
from vrt_test_inventory import enumerate_inventory

ENUMERATION = Path(__file__).parent / "fixtures/vrt26/enumeration.json"
SCOPE = "ui-3"
CASE_HEADER = "VRT: Failed XCTest cases:"
UNAVAILABLE = "VRT: Failed XCTest identifiers unavailable."
ASSERTION = "synthetic assertion must stay in the artifact"
CORRUPT = "synthetic corrupt xcresult value"
WORKER_XCODEBUILD = """#!/bin/bash
set -eu
while [[ $# -gt 0 ]]; do
    case "$1" in
        -destination) printf '%s\\n' "$2"; shift ;;
        -only-testing:*)
            if [[ "$MOCK_RESULT" == parallel-timing ]]; then
                identifier="${1#-only-testing:SuwopVRTUI/}"
                printf "Test Case '-[SuwopVRTUI.%s %s]' passed (1.000 seconds).\\n" \
                    "${identifier%/*}" "${identifier##*/}"
            else
                printf '%s\\n' "${1#-only-testing:}"
            fi
            ;;
        -resultBundlePath) mkdir "$2"; shift ;;
    esac
    shift
done
if [[ "$MOCK_RESULT" == parallel-timing ]]; then exit 0; fi
exit 65
"""
SHIMS = r"""
uname() { case "$1" in -s) echo Darwin ;; -m) echo arm64 ;; esac; }
mise() { :; }
sleep() {
    if [[ "$1:$MOCK_RESULT" == 1:settling-shutdown ]]; then
        touch primary-shutdown-settled
    elif [[ "$1:$MOCK_RESULT" == 1:stuck-shutdown ]]; then
        # Advance the polling deadline without adding seconds to the infra suite.
        SECONDS=$((SECONDS + 20))
    else
        command sleep "$@"
    fi
}
simslim() {
    if [[ "$1" == --version ]]; then echo 'simslim 0.12.2';
    elif [[ "$MOCK_RESULT" == teardown || "$MOCK_RESULT" == stuck-delete ||
        "$MOCK_RESULT" == both-shutdown ]]; then return 65
    elif [[ ( "$MOCK_RESULT" == orphan || "$MOCK_RESULT" == stuck-worker ) &&
        "$1:$2" == on:MOCK-VRT-DEVICE ]]; then
        "$MOCK_PYTHON" -B -c '
import os, subprocess, sys
from pathlib import Path
child = subprocess.Popen(
    [sys.executable, "-c", "import time; time.sleep(15)"],
    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
)
Path("worker-child-pid").write_text(str(child.pid))
Path("worker-group").write_text(str(os.getpgrp()))
sys.exit(65)
'
    elif [[ "$MOCK_RESULT" == stuck-worker && "$1:$2" == on:MOCK-SECOND-DEVICE ]]; then
        sleep 12
    elif [[ "$MOCK_RESULT" == stuck-live-worker && "$1:$2" == on:MOCK-VRT-DEVICE ]]; then
        "$MOCK_PYTHON" -B -c '
import os, time
from pathlib import Path
Path("worker-group").write_text(str(os.getpgrp()))
time.sleep(12)
'
    fi
}
kill() {
    if [[ ( "$MOCK_RESULT" == stuck-worker || "$MOCK_RESULT" == stuck-live-worker ) &&
        -f worker-group && "${3:-}" == "-$(cat worker-group)" ]]; then
        case "$1" in
            -0) return 0 ;;
            -TERM) echo "$3" >> worker-drain-attempts ;;
        esac
        if [[ "$MOCK_RESULT" == stuck-live-worker ]]; then return 0; fi
    fi
    builtin kill "$@"
}
uv() {
    shift 3
    local helper="${1#scripts/}"
    shift
    case "$helper:$1" in
        vrt.py:device)
            cat > /dev/null
            if [[ $# == 1 ]]; then echo MOCK-VRT-DEVICE;
            elif [[ -e worker-installed ]]; then echo MOCK-SECOND-DEVICE; fi
            ;;
        vrt.py:bounded-simctl)
            if [[ "$MOCK_RESULT" == stuck-delete && "$3" == delete ]]; then
                shift 2
                "$MOCK_PYTHON" -B "$MOCK_SCRIPTS/$helper" bounded-simctl 1 "$@"
            elif [[ "$MOCK_RESULT" == *-shutdown && "$3:$4" == shutdown:MOCK-VRT-DEVICE ]]; then
                local shutdown_timeout=1
                if [[ "$MOCK_RESULT" == interrupted-shutdown ]] &&
                    [[ -e primary-shutdown-requested ]]; then
                    shutdown_timeout=8
                fi
                shift 2
                "$MOCK_PYTHON" -B "$MOCK_SCRIPTS/$helper" bounded-simctl "$shutdown_timeout" "$@"
            else
                "$MOCK_PYTHON" -B "$MOCK_SCRIPTS/$helper" "$@"
            fi
            ;;
        vrt_lanes.py:begin) : ;;
        simulator_products.py:prepare-vrt) echo fixture.xctestrun ;;
        *) "$MOCK_PYTHON" -B "$MOCK_SCRIPTS/$helper" "$@" ;;
    esac
}
xcodebuild() {
    if [[ "$1" == -version ]]; then printf 'Xcode 26.4.1\nBuild version 17E202\n'; return; fi
    local enumeration="$MOCK_ENUMERATION"
    while [[ $# -gt 0 ]]; do
        case "$1" in
            -only-testing:SuwopVRTUI) enumeration="$MOCK_UI_ENUMERATION" ;;
            -test-enumeration-output-path) cp "$enumeration" "$2"; return ;;
            -resultBundlePath)
                if [[ "$MOCK_RESULT" != missing ]]; then mkdir "$2"; fi
                echo 'original compare log'
                return 65
                ;;
        esac
        shift
    done
    return 99
}
"""
XCRUN = """#!/bin/bash
case "$1:$2" in
    simctl:list)
        if [[ "$MOCK_RESULT" == create && -e create-started && ! -e worker-installed ]]; then
            echo 'worker not published' >&2
        fi
        if [[ "$MOCK_RESULT" == *-shutdown ]]; then
            state=Booted
            if [[ "$MOCK_RESULT" == settling-shutdown && -e primary-shutdown-requested ]]; then
                state='Shutting Down'
                if [[ -e primary-shutdown-settled ]]; then state=Shutdown; fi
            fi
            device='"udid":"MOCK-VRT-DEVICE"'
            printf '{"devices":{"mock-runtime":[{%s,"state":"%s"}]}}\n' "$device" "$state"
        else
            echo '{}'
        fi
        ;;
    simctl:create)
        if [[ "$MOCK_RESULT" == create ]]; then
            touch create-started
            read -r release || exit 99
            [[ "$release" == continue ]] || exit 99
        fi
        touch worker-installed
        echo MOCK-SECOND-DEVICE
        ;;
    simctl:shutdown)
        if [[ "$3" == MOCK-VRT-DEVICE ]]; then
            case "$MOCK_RESULT" in
                slow-shutdown)
                    if [[ ! -e primary-shutdown-requested ]]; then
                        touch primary-shutdown-requested
                        exec sleep 15
                    fi
                    ;;
                settling-shutdown)
                    if [[ ! -e primary-shutdown-requested ]]; then
                        touch primary-shutdown-requested
                        exec sleep 15
                    fi
                    echo 'already shutting down' >&2
                    exit 65
                    ;;
                stuck-shutdown|both-shutdown) exec sleep 15 ;;
                interrupted-shutdown)
                    if [[ ! -e primary-shutdown-requested ]]; then
                        touch primary-shutdown-requested
                        exec sleep 15
                    fi
                    touch primary-recovery-started
                    read -r release || exit 99
                    [[ "$release" == continue ]] || exit 99
                    touch primary-recovery-finished
                    ;;
            esac
        fi
        if [[ "$MOCK_RESULT" == orphan && -f worker-child-pid ]] &&
            kill -0 "$(cat worker-child-pid)" 2>/dev/null; then
            touch child-alive-at-shutdown
        fi
        echo "shutdown $3"
        ;;
    simctl:delete)
        [[ "$3" == MOCK-SECOND-DEVICE ]] || exit 99
        echo delete-started
        if [[ "$MOCK_RESULT" == both-shutdown ]]; then
            echo 'synthetic secondary delete failure' >&2
            exit 65
        fi
        if [[ "$MOCK_RESULT" == teardown || "$MOCK_RESULT" == stuck-delete ]]; then
            echo $$ > delete-pid
            touch delete-started
            read -r release || exit 99
            [[ "$release" == continue ]] || exit 99
        fi
        rm worker-installed
        ;;
    xcresulttool:get)
        if [[ "$MOCK_RESULT" == tool-error ]]; then
            echo 'synthetic tool stderr' >&2
            exit 64
        fi
        cat "$MOCK_INVENTORY"
        ;;
    *) exit 99 ;;
esac
"""


def failure_tree(identifiers):
    suites = {}
    for identifier in identifiers:
        _, suite, _ = identifier.split("/")
        suites.setdefault(suite, []).append(
            {
                "nodeType": "Test Case",
                "result": "Failed",
                "nodeIdentifier": identifier.split("/", 1)[1] + "()",
                "nodeIdentifierURL": "test://com.apple.xcode/Suwop/" + identifier,
                "children": [{"nodeType": "Failure Message", "name": ASSERTION}],
            }
        )
    bundle = {
        "nodeType": "UI test bundle",
        "name": "SuwopVRTUI",
        "children": [
            {"nodeType": "Test Suite", "name": suite, "children": children}
            for suite, children in suites.items()
        ],
    }
    return {"testNodes": [{"nodeType": "Test Plan", "children": [bundle]}]}


class CompareFailureTests(unittest.TestCase):
    def set_audited_inventory(self, environment, rows):
        enumeration = Path(environment["MOCK_UI_ENUMERATION"])
        raw = lanes.read(enumeration)
        raw["values"][0]["enabledTests"] = [{"identifier": row["id"] + "()"} for row in rows]
        lanes.write(enumeration, raw)

    def fixture(self, root, scenario, payload):
        commands = root / "bin"
        commands.mkdir()
        (commands / "xcrun").write_text(XCRUN)
        (commands / "xcrun").chmod(0o755)
        # run_worker uses exec, which bypasses the shell function below.
        command = commands / "xcodebuild"
        command.write_text(WORKER_XCODEBUILD)
        command.chmod(0o755)
        (root / "shims").write_text(SHIMS)
        (root / "tests.json").write_text(payload)
        ui_enumeration = lanes.read(ENUMERATION)
        plan = ui_enumeration["values"][0]
        plan["enabledTests"] = [
            entry for entry in plan["enabledTests"] if entry["identifier"].startswith("SuwopVRTUI/")
        ]
        lanes.write(root / "enum-ui.json", ui_enumeration)
        scripts = root / "scripts"
        scripts.mkdir()
        (scripts / "vrt.sh").write_bytes((vrt.ROOT / "scripts/vrt.sh").read_bytes())
        return scripts / "vrt.sh", {
            **os.environ,
            "PATH": str(commands) + os.pathsep + os.environ["PATH"],
            "BASH_ENV": str(root / "shims"),
            "MOCK_PYTHON": sys.executable,
            "MOCK_SCRIPTS": str(vrt.ROOT / "scripts"),
            "MOCK_ENUMERATION": str(ENUMERATION),
            "MOCK_UI_ENUMERATION": str(root / "enum-ui.json"),
            "MOCK_INVENTORY": str(root / "tests.json"),
            "MOCK_RESULT": scenario,
            "SUWOP_SIMULATOR_PRODUCTS": str(root / "prebuilt"),
            "SUWOP_VRT_UI_PLAN": "",
            "SUWOP_VRT_UI_WORKERS": "1",
        }

    def run_failure(self, root, scenario, payload):
        script, env = self.fixture(root, scenario, payload)
        result = subprocess.run(  # noqa: S603 - fixed shell and isolated fake tool fixture
            ["/bin/bash", str(script), "--ci-lane", SCOPE],
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
            timeout=15,
        )
        (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
        self.assertEqual(result.returncode, 1, result.stderr)  # Existing failed CI lane status.
        self.assertIn("original compare log", result.stdout)
        self.assertEqual((artifacts / "compare.log").read_text(), "original compare log\n")
        stages = (artifacts / "stages.tsv").read_text().splitlines()
        self.assertRegex(stages[-1], r"^compare\t\d+\t65$")
        self.assertFalse(lanes.read(artifacts / "lane-report.json")["lane_passed"])
        self.assertEqual((artifacts / "shutdown.log").read_text(), "shutdown MOCK-VRT-DEVICE\n")
        self.assertFalse((root / "DerivedData/VRT.lock").exists())
        return result.stdout + result.stderr, artifacts

    def test_parallel_ui_failure_collects_both_workers_and_tears_down_their_simulators(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            script, env = self.fixture(root, "missing", "{}")
            self.set_audited_inventory(env, lanes.read(lanes.AUDITED_UI_PLAN))
            output = root / "github-output"
            result = subprocess.run(  # noqa: S603 - fixed shell and isolated fake tool fixture
                ["/bin/bash", str(script), "--ci-lane", SCOPE],
                cwd=root,
                env={
                    **env,
                    "SUWOP_VRT_UI_PLAN": "audited-17",
                    "SUWOP_VRT_UI_WORKERS": "2",
                    "GITHUB_OUTPUT": str(output),
                },
                capture_output=True,
                text=True,
                timeout=15,
            )
            self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
            (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
            for name, device in zip(
                lanes.UI_WORKERS, ("MOCK-VRT-DEVICE", "MOCK-SECOND-DEVICE"), strict=True
            ):
                worker = artifacts / name
                log = (worker / "compare.log").read_text().splitlines()
                self.assertEqual(log[0], f"platform=iOS Simulator,id={device}")
                self.assertEqual(log[1:], (worker / "only-testing.txt").read_text().splitlines())
            stages = (artifacts / "stages.tsv").read_text().splitlines()
            self.assertRegex(stages[-1], r"^compare\t\d+\t65$")
            self.assertFalse(lanes.read(artifacts / "lane-report.json")["lane_passed"])
            self.assertEqual((artifacts / "shutdown.log").read_text(), "shutdown MOCK-VRT-DEVICE\n")
            self.assertTrue((artifacts / "second-shutdown.log").exists())
            self.assertTrue((artifacts / "second-delete.log").exists())
            self.assertFalse((root / "worker-installed").exists())
            self.assertFalse((root / "DerivedData/VRT.lock").exists())
            self.assertFalse(output.exists())

    def test_audited_plan_normal_shell_entry_selects_the_same_cases_in_both_modes(self):
        rows = lanes.read(lanes.AUDITED_UI_PLAN)
        expected = {row["id"] for row in rows if row["lane"] == 3}
        for workers in (1, 2):
            with self.subTest(workers=workers), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                scenario = "parallel-timing" if workers == 2 else "missing"
                script, environment = self.fixture(root, scenario, "{}")
                self.set_audited_inventory(environment, rows)
                result = subprocess.run(  # noqa: S603 - fixed shell and isolated fake tool fixture
                    ["/bin/bash", str(script), "--ci-lane", SCOPE],
                    cwd=root,
                    env={
                        **environment,
                        "SUWOP_VRT_UI_PLAN": "audited-17",
                        "SUWOP_VRT_UI_WORKERS": str(workers),
                    },
                    capture_output=True,
                    text=True,
                    timeout=15,
                )
                (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                stages = (artifacts / "stages.tsv").read_text().splitlines()
                if workers == 2:
                    self.assertTrue(
                        any(line.endswith("\t0") for line in stages if line.startswith("compare\t"))
                    )
                    compare_log = artifacts / "compare.log"
                    durations = root / "durations.json"
                    with (
                        patch.object(lanes, "DURATIONS", durations),
                        patch.object(sys, "argv", ["vrt_lanes.py", "durations", str(compare_log)]),
                    ):
                        self.assertEqual(lanes.main(), 0)
                    self.assertEqual(lanes.read(durations)["seconds"], dict.fromkeys(expected, 1))
                else:
                    self.assertRegex(stages[-1], r"^compare\t\d+\t65$")
                lists = sorted(artifacts.rglob("only-testing.txt"))
                self.assertEqual(len(lists), workers)
                selected = [case for listing in lists for case in listing.read_text().splitlines()]
                self.assertEqual(sorted(selected), sorted(expected))
                self.assertFalse((root / "DerivedData/VRT.lock").exists())

    def test_exited_worker_does_not_leave_child_running_during_shutdown(self):
        self.check_exited_worker("orphan")

    def test_undrained_worker_retries_cleanup_and_blocks_photokit(self):
        self.check_exited_worker("stuck-worker")

    def check_exited_worker(self, scenario):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            script, env = self.fixture(root, scenario, "{}")
            output = root / "github-output"
            marker = root / "worker-child-pid"
            env.update(SUWOP_VRT_HOST_WORKERS="2", GITHUB_OUTPUT=str(output))
            try:
                result = subprocess.run(  # noqa: S603 - fixed shell and isolated fake tool fixture
                    ["/bin/bash", str(script), "--ci-lane", "host-snapshots"],
                    cwd=root,
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=10,
                )
                self.assertTrue(marker.exists(), result.stderr)
                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertFalse((root / "child-alive-at-shutdown").exists())
                (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
                stages = (artifacts / "stages.tsv").read_text()
                self.assertRegex(stages, r"(?m)^slim\t\d+\t65$")
                if scenario == "stuck-worker":
                    group = (root / "worker-group").read_text()
                    attempts = (root / "worker-drain-attempts").read_text().splitlines()
                    self.assertEqual(attempts, [f"-{group}", f"-{group}"])
                    self.assertFalse(output.exists())
                    self.assertIn("A VRT worker process group is still running.", result.stderr)
                else:
                    self.assertEqual(output.read_text(), "simulators-stopped=true\n")
                self.assertEqual(
                    (artifacts / "shutdown.log").read_text(), "shutdown MOCK-VRT-DEVICE\n"
                )
                self.assertFalse((root / "DerivedData/VRT.lock").exists())
            finally:
                if marker.is_file():
                    with suppress(ProcessLookupError):
                        os.kill(int(marker.read_text()), signal.SIGKILL)

    def test_cancellation_with_a_live_stuck_worker_finishes_without_photokit_handoff(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            script, env = self.fixture(root, "stuck-live-worker", "{}")
            output = root / "github-output"
            marker = root / "worker-group"
            env.update(SUWOP_VRT_HOST_WORKERS="2", GITHUB_OUTPUT=str(output))
            console = root / "console.log"
            with (
                console.open("w") as log,
                subprocess.Popen(  # noqa: S603
                    ["/bin/bash", str(script), "--ci-lane", "host-snapshots"],
                    cwd=root,
                    env=env,
                    stdout=log,
                    stderr=subprocess.STDOUT,
                    start_new_session=True,
                    text=True,
                ) as process,
            ):
                try:
                    self.wait_for_transition(marker, process)
                    os.kill(process.pid, signal.SIGTERM)
                    process.wait(timeout=7)
                finally:
                    if process.poll() is None:
                        os.killpg(process.pid, signal.SIGKILL)
                    if marker.is_file():
                        with suppress(ProcessLookupError):
                            os.killpg(int(marker.read_text()), signal.SIGKILL)
            self.assertEqual(process.returncode, 143, console.read_text())
            self.assertFalse(output.exists())
            (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
            self.assertIn(
                "A VRT worker process group is still running.", (artifacts / "slim.log").read_text()
            )
            self.assertIn("shutdown MOCK-VRT-DEVICE", (artifacts / "shutdown.log").read_text())
            self.assertFalse((root / "DerivedData/VRT.lock").exists())

    def test_group_cancellation_during_create_and_delete_finishes_teardown(self):
        for interrupt in (signal.SIGTERM, signal.SIGINT):
            for scenario, marker in (("create", "create-started"), ("teardown", "delete-started")):
                with self.subTest(interrupt=interrupt, scenario=scenario):
                    self.check_worker_transition(interrupt, scenario, marker)

    def test_unconfirmed_creation_blocks_photokit(self):
        self.check_worker_transition(None, "create", "create-started")

    def test_host_handoff_waits_for_slow_shutdown_and_rejects_stuck_shutdown(self):
        for scenario in ("slow-shutdown", "settling-shutdown", "stuck-shutdown"):
            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                script, env = self.fixture(root, scenario, "{}")
                output = root / "github-output"
                result = subprocess.run(  # noqa: S603 - fixed shell and isolated fake tool fixture
                    ["/bin/bash", str(script), "--ci-lane", "host-snapshots"],
                    cwd=root,
                    env={**env, "GITHUB_OUTPUT": str(output)},
                    capture_output=True,
                    text=True,
                    timeout=12,
                )
                (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
                shutdown = (artifacts / "shutdown.log").read_text()
                if scenario == "slow-shutdown":
                    self.assertIn("simctl shutdown timed out", shutdown)
                    self.assertTrue(shutdown.endswith("shutdown MOCK-VRT-DEVICE\n"), result.stderr)
                    self.assertEqual(output.read_text(), "simulators-stopped=true\n")
                elif scenario == "settling-shutdown":
                    self.assertIn("already shutting down", shutdown)
                    self.assertTrue((root / "primary-shutdown-settled").exists(), result.stderr)
                    self.assertEqual(output.read_text(), "simulators-stopped=true\n")
                else:
                    self.assertIn("simctl shutdown timed out", shutdown)
                    self.assertIn("not confirmed shut down", shutdown)
                    self.assertFalse(output.exists())
                self.assertFalse(lanes.read(artifacts / "lane-report.json")["lane_passed"])
                self.assertFalse((root / "DerivedData/VRT.lock").exists())

    def test_cancellation_during_primary_shutdown_recovery_blocks_handoff(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            script, env = self.fixture(root, "interrupted-shutdown", "{}")
            output = root / "github-output"
            with subprocess.Popen(  # noqa: S603 - fixed shell and isolated fake tool fixture
                ["/bin/bash", str(script), "--ci-lane", "host-snapshots"],
                cwd=root,
                env={**env, "GITHUB_OUTPUT": str(output)},
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                start_new_session=True,
                text=True,
            ) as process:
                try:
                    self.wait_for_transition(root / "primary-recovery-started", process)
                    os.kill(process.pid, signal.SIGTERM)
                    log, _ = process.communicate(input="continue\n", timeout=10)
                finally:
                    if process.poll() is None:
                        os.killpg(process.pid, signal.SIGKILL)
            self.assertEqual(process.returncode, 143, log)
            self.assertTrue((root / "primary-recovery-finished").exists(), log)
            self.assertFalse(output.exists())
            self.assertFalse((root / "DerivedData/VRT.lock").exists())

    def test_primary_shutdown_failure_is_reported_after_failed_secondary_delete(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            script, env = self.fixture(root, "both-shutdown", "{}")
            output = root / "github-output"
            result = subprocess.run(  # noqa: S603 - fixed shell and isolated fake tool fixture
                ["/bin/bash", str(script), "--ci-lane", "host-snapshots"],
                cwd=root,
                env={**env, "GITHUB_OUTPUT": str(output), "SUWOP_VRT_HOST_WORKERS": "2"},
                capture_output=True,
                text=True,
                timeout=12,
            )
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("VRT simulator shutdown failed; inspect shutdown.log.", result.stderr)
            self.assertFalse(output.exists())
            (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
            self.assertIn("simctl shutdown timed out", (artifacts / "shutdown.log").read_text())
            self.assertIn(
                "synthetic secondary delete failure", (artifacts / "second-delete.log").read_text()
            )

    def test_stuck_delete_is_bounded_and_blocks_photokit(self):
        for stale_worker in (False, True):
            with self.subTest(stale_worker=stale_worker):
                self.check_stuck_delete(stale_worker)

    def check_stuck_delete(self, stale_worker):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            script, env = self.fixture(root, "stuck-delete", "{}")
            if stale_worker:
                (root / "worker-installed").touch()
            output = root / "github-output"
            env.update(SUWOP_VRT_HOST_WORKERS="2", GITHUB_OUTPUT=str(output))
            with subprocess.Popen(  # noqa: S603 - fixed shell and isolated fake tool fixture
                ["/bin/bash", str(script), "--ci-lane", "host-snapshots"],
                cwd=root,
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                start_new_session=True,
                text=True,
            ) as process:
                try:
                    self.wait_for_transition(root / "delete-started", process)
                    # Keep stdin open so simctl never gets the reply that releases it.
                    self.assertEqual(process.wait(timeout=5), 1)
                finally:
                    if process.poll() is None:
                        os.killpg(process.pid, signal.SIGKILL)
            self.assertFalse(output.exists())
            self.assertFalse((root / "DerivedData/VRT.lock").exists())
            (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
            self.assertIn("simctl delete timed out", (artifacts / "second-delete.log").read_text())
            if stale_worker:
                self.assertIn(
                    "simctl delete timed out", (artifacts / "second-reclaim-delete.log").read_text()
                )
            self.assertFalse(lanes.read(artifacts / "lane-report.json")["lane_passed"])
            with self.assertRaises(ProcessLookupError):
                os.kill(int((root / "delete-pid").read_text()), 0)

    def check_worker_transition(self, interrupt, scenario, marker):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            script, env = self.fixture(root, scenario, "{}")
            output = root / "github-output"
            env.update(SUWOP_VRT_HOST_WORKERS="2", GITHUB_OUTPUT=str(output))
            with subprocess.Popen(  # noqa: S603 - fixed shell and isolated fake tool fixture
                ["/bin/bash", str(script), "--ci-lane", "host-snapshots"],
                cwd=root,
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                start_new_session=True,
                text=True,
            ) as process:
                try:
                    self.wait_for_transition(root / marker, process)
                    if interrupt:
                        os.killpg(process.pid, interrupt)
                    reply = "continue\n" if interrupt else "failed\n"
                    log, _ = process.communicate(input=reply, timeout=10)
                finally:
                    if process.poll() is None:
                        os.killpg(process.pid, signal.SIGKILL)
            self.assertEqual(process.returncode, 128 + interrupt if interrupt else 1, log)
            self.assertFalse((root / "worker-installed").exists(), log)
            self.assertFalse((root / "DerivedData/VRT.lock").exists())
            (artifacts,) = (root / "DerivedData/VRTArtifacts").iterdir()
            if interrupt:
                self.assertEqual(output.read_text(), "simulators-stopped=true\n")
                self.assertTrue((artifacts / "second-delete.log").exists(), log)
            else:
                self.assertFalse(output.exists(), log)
                self.assertIn("Second VRT simulator creation could not be confirmed", log)
                self.assertIn("worker not published", (artifacts / "second-lookup.log").read_text())
            self.assertFalse(lanes.read(artifacts / "lane-report.json")["lane_passed"])

    def wait_for_transition(self, marker, process):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline and process.poll() is None:
            if marker.exists():
                return
            time.sleep(0.02)
        self.fail(f"simulator did not reach {marker.name}")

    def test_compare_failure_prints_only_bounded_case_identifiers_and_keeps_raw_result(self):
        registered = enumerate_inventory(lanes.read(ENUMERATION))
        identifiers = lanes.selection(registered, SCOPE)[:10]
        self.assertEqual(len(identifiers), 10)
        payload = json.dumps(failure_tree(identifiers))
        with tempfile.TemporaryDirectory() as temp:
            output, artifacts = self.run_failure(Path(temp), "valid", payload)
            lines = output.splitlines()
            first = lines.index(CASE_HEADER) + 1
            self.assertEqual(lines[first : first + 8], identifiers[:8])
            self.assertEqual(lines[first + 8], "VRT: Additional failed XCTest identifiers omitted.")
            self.assertNotIn(identifiers[8], output)
            self.assertNotIn(ASSERTION, output)
            self.assertEqual((artifacts / "test-inventory.log").read_text(), payload)

    def test_missing_malformed_unregistered_or_unreadable_result_keeps_compare_failure(self):
        unregistered = json.dumps(failure_tree(["SuwopVRTUI/UnknownTests/testSynthetic"]))
        for scenario, payload in (
            ("missing", CORRUPT),
            ("malformed", CORRUPT),
            ("unregistered", unregistered),
            ("tool-error", CORRUPT),
        ):
            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temp:
                output, artifacts = self.run_failure(Path(temp), scenario, payload)
                self.assertEqual(output.count(UNAVAILABLE), 1)
                for detail in (CASE_HEADER, CORRUPT, "testSynthetic", "synthetic tool stderr"):
                    self.assertNotIn(detail, output)
                if scenario == "tool-error":
                    self.assertEqual(
                        (artifacts / "test-inventory.stderr.log").read_text(),
                        "synthetic tool stderr\n",
                    )
