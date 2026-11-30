"""Cover checkout-owned device selection without touching simulators."""

import contextlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import vrt
import vrt_parallel_ui as workers


class SecondarySimulatorTests(unittest.TestCase):
    def test_lane_reports_both_worker_failures(self):
        enumeration = Path(__file__).parent / "fixtures/vrt26/enumeration.json"
        registered = workers.vrt_lanes.enumerate_inventory(json.loads(enumeration.read_text()))
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "DerivedData").mkdir()
            artifacts = root / "evidence"
            artifacts.mkdir()
            workers.vrt_lanes.write(
                artifacts / "registered-tests.json", {"schema_version": 1, "bundles": registered}
            )

            def fail_worker(directory, *_args):
                raise ValueError(f"could not prepare {directory.name}")

            with (
                patch.object(vrt, "ROOT", root),
                patch.object(workers, "run_worker", side_effect=fail_worker),
                self.assertRaisesRegex(
                    ValueError,
                    r"worker-1: could not prepare worker-1\nworker-2: could not prepare worker-2",
                ),
            ):
                workers.run_lane(
                    artifacts,
                    "ui-2",
                    root / "products",
                    "A0000000-0000-4000-A000-000000000001",
                    "B0000000-0000-4000-A000-000000000002",
                )

    def test_profile_json_and_diagnostics_are_separate(self):
        with tempfile.TemporaryDirectory() as temp:
            stdout = Path(temp) / "profile.json"
            stderr = Path(temp) / "profile.stderr.log"
            workers.run_logged(
                [
                    sys.executable,
                    "-c",
                    'import sys; print(\'{"ok":true}\'); print("diagnostic", file=sys.stderr)',
                ],
                stdout,
                [],
                stderr_log=stderr,
            )
            self.assertEqual(json.loads(stdout.read_text()), {"ok": True})
            self.assertEqual(stderr.read_text(), "diagnostic\n")

    def test_secondary_lookup_recovers_only_the_exact_checkout_owned_device(self):
        primary = vrt.simulator_name("1")
        secondary = vrt.simulator_name("2")
        self.assertNotEqual(primary, secondary)
        self.assertEqual(secondary, vrt.simulator_name("2"))
        config = vrt.CONFIG
        runtime = {
            "identifier": config["runtime"],
            "isAvailable": True,
            "version": config["runtime_version"],
            "buildversion": config["runtime_build"],
        }
        devices = [
            {
                "name": name,
                "udid": f"device-{index}",
                "isAvailable": True,
                "deviceTypeIdentifier": config["device"],
            }
            for index, name in enumerate((primary, secondary, secondary + " lookalike"))
        ]
        registry = {"runtimes": [runtime], "devices": {config["runtime"]: devices}}
        output = io.StringIO()
        with (
            patch("sys.stdin", io.StringIO(json.dumps(registry))),
            contextlib.redirect_stdout(output),
        ):
            vrt.device("2")
        self.assertEqual(output.getvalue(), "device-1\n")

    def test_same_simulator_cannot_be_shared_by_both_workers(self):
        device = "A0000000-0000-4000-A000-000000000001"
        with self.assertRaisesRegex(ValueError, "distinct simulators"):
            workers.run_lane(Path(), "ui-2", Path(), device, device.lower())
