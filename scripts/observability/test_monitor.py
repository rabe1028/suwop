import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts.observability import monitor


def metrics(now, **kw):
    return {"at": now, "cpuSeconds": now * 0.51, "freeBytes": 40 * monitor.GIB, **kw}


class WatchdogTests(unittest.TestCase):
    def test_sustained_and_recovery(self):
        state = {}
        for now in range(0, 931, 30):
            state = monitor.evaluate(state, 1, metrics(now, active=1), now)
            self.assertEqual("high_cpu" in state["alerts"], now >= 300)
            self.assertEqual("matching_stalled" in state["alerts"], now >= 900)
        moved = monitor.evaluate(state, 1, metrics(960, active=1, temporaryBytes=100), 960)
        self.assertEqual(moved["alerts"], ["high_cpu"])
        self.assertFalse(monitor.evaluate(moved, 1, metrics(2000), 2000)["alerts"])
        self.assertFalse(monitor.evaluate(state, 2, metrics(960), 960)["alerts"])
        self.assertFalse(monitor.evaluate(state, None, None, 960)["alerts"])

    def test_short_retries_between_ticks_are_monitored_until_progress_or_stop(self):
        state = {}
        for now in range(0, 961, 30):
            # Each request and cleanup finishes between the 30-second ticks.
            sample = metrics(now, active=0, hintAttempts=now // 60 + 1, hintSteps=7)
            state = monitor.evaluate(state, 1, sample, now)
        self.assertIn("matching_stalled", state["alerts"])
        moved = metrics(990, active=0, hintAttempts=18, hintSteps=8)
        self.assertNotIn("matching_stalled", monitor.evaluate(state, 1, moved, 990)["alerts"])
        for now in range(990, 1141, 30):
            sample = metrics(now, active=0, hintAttempts=17, hintSteps=7)
            state = monitor.evaluate(state, 1, sample, now)
        self.assertNotIn("matching_stalled", state["alerts"])

    def test_disconnect_preview_and_recovery(self):
        state = monitor.evaluate({}, 1, metrics(0), 0)
        self.assertEqual(monitor.evaluate(state, 1, None, 90)["alerts"], ["telemetry_missing"])
        state = monitor.evaluate(state, 1, metrics(30, previewRequests=100, previewFailures=1), 30)
        self.assertFalse(state["alerts"])
        state = monitor.evaluate(state, 1, metrics(60, previewRequests=101, previewFailures=2), 60)
        self.assertEqual(state["alerts"], ["preview_errors"])

    def test_identity_and_profile_redaction(self):
        with (
            patch.object(monitor, "process", return_value=(10, 0)),
            patch.object(monitor.subprocess, "run") as command,
        ):
            self.assertEqual(monitor.capture(None, 9, 0, []), "target_changed")
            command.assert_not_called()
        raw = (
            "Path: /private/file\nSort by top of stack:\n"
            "  doWork  (in SuwopmacOS)  32\nBinary Images:\n/private"
        )
        self.assertEqual(
            monitor.symbols(raw), [{"symbol": "doWork", "image": "SuwopmacOS", "samples": 32}]
        )
        self.assertIsNone(
            monitor.decode(
                json.dumps(
                    {
                        "resourceMetrics": [
                            {
                                "resource": {
                                    "attributes": [
                                        {"key": "service.name", "value": {"stringValue": "suwop"}},
                                        {"key": "process.pid", "value": {"intValue": "89"}},
                                    ]
                                }
                            }
                        ]
                    }
                ),
                99,
            )
        )

    def test_tick_uses_time_after_reading_a_concurrent_sample(self):
        now = [2000.0]

        def read_sample(*_):
            now[0] += 0.08
            return metrics(2000.059)

        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(monitor, "ROOT", Path(folder)),
            patch.object(monitor.sys, "argv", ["monitor.py", "tick"]),
            patch.object(monitor.time, "time", side_effect=lambda: now[0]),
            patch.object(monitor, "process", return_value=(10, 20)),
            patch.object(monitor, "latest", side_effect=read_sample),
            patch.object(monitor, "capture", return_value="unexpected") as capture,
        ):
            path = Path(folder) / "status.json"
            monitor.save(path, {"pid": 10, "started": 1800, "checked": 1970})
            monitor.main()
            state = json.loads(path.read_text())
            self.assertEqual(state["alerts"], [])
            self.assertEqual(state["metrics"]["at"], 2000.059)
            capture.assert_not_called()

    def test_throttled_capture(self):
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(monitor, "process", return_value=(10, 20)),
            patch.object(monitor, "capture", return_value="saved") as capture,
        ):
            root = Path(folder)
            state = {}
            for now in [2000, 2030, 2060]:
                sample = metrics(now)
                sample["freeBytes"] = 28 * monitor.GIB
                with (
                    patch.object(monitor, "latest", return_value=sample),
                    patch.object(monitor.time, "time", return_value=now),
                ):
                    monitor.update(root, state)
                state = json.loads((root / "status.json").read_text())
            self.assertEqual(capture.call_count, 1)
            self.assertEqual(
                state["events"], [{"at": 2000, "capture": "saved", "alerts": ["low_disk"]}]
            )
