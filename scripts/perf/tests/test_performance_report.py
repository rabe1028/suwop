"""Latency reports must not interpret missing or truncated measurements as passes."""

import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts.perf import performance_report


class PerformanceReportTests(unittest.TestCase):
    def report(self, events, *args, dropped=0):
        with tempfile.TemporaryDirectory() as directory:
            trace = Path(directory) / "trace.json"
            trace.write_text(json.dumps({"traceEvents": events, "droppedEvents": dropped}))
            with (
                patch("sys.argv", ["performance_report", str(trace), *args]),
                contextlib.redirect_stdout(io.StringIO()) as output,
            ):
                failed = performance_report.main()
            return failed, json.loads(output.getvalue())

    def test_latency_percentiles_and_regression_gate(self):
        events = [
            {"name": "mainActorDelay", "ph": "X", "dur": duration}
            for duration in [1_000, 2_000, 300_000]
        ]
        failed, report = self.report(events, "--max-ui-delay-p95-ms", "100")
        self.assertTrue(failed)
        self.assertEqual(report["after"]["phases"]["mainActorDelay"]["p95_ms"], 300)

    def test_missing_preview_and_truncated_trace_fail(self):
        self.assertTrue(self.report([], "--max-preview-p95-ms", "1000")[0])
        self.assertTrue(self.report([], dropped=1)[0])

    def test_maximum_gate_catches_a_rare_freeze_hidden_by_p95(self):
        events = [{"name": "mainActorDelay", "ph": "X", "dur": 10_000}] * 100
        events.append({"name": "mainActorDelay", "ph": "X", "dur": 3_900_000})
        self.assertFalse(self.report(events, "--max-ui-delay-p95-ms", "100")[0])
        self.assertTrue(self.report(events, "--max-ui-delay-ms", "1000")[0])
        self.assertTrue(self.report([], "--max-ui-delay-ms", "1000")[0])

    def test_decode_gate_requires_decode_samples(self):
        self.assertTrue(self.report([], "--max-snapshot-decode-p95-ms", "4000")[0])
        events = [{"name": "snapshotDecode", "ph": "X", "dur": 4_800_000}]
        self.assertTrue(self.report(events, "--max-snapshot-decode-p95-ms", "4000")[0])

    def test_valid_sample_passes(self):
        events = [{"name": "previewImage", "ph": "X", "dur": 10_000}]
        self.assertFalse(self.report(events, "--max-preview-p95-ms", "1000")[0])

    def test_load_alone_does_not_satisfy_end_to_end_preview_gate(self):
        events = [{"name": "previewImage", "ph": "X", "dur": 10_000}]
        self.assertTrue(self.report(events, "--max-preview-request-p95-ms", "1000")[0])
        events.append({"name": "previewRequest", "ph": "X", "dur": 2_000_000})
        self.assertTrue(self.report(events, "--max-preview-request-p95-ms", "1000")[0])

    def test_snapshot_component_alone_does_not_satisfy_runtime_gate(self):
        events = [{"name": "snapshotDecode", "ph": "X", "dur": 10_000}]
        self.assertTrue(self.report(events, "--max-snapshot-runtime-p95-ms", "1000")[0])
        events.append({"name": "snapshotRuntime", "ph": "X", "dur": 2_000_000})
        self.assertTrue(self.report(events, "--max-snapshot-runtime-p95-ms", "1000")[0])
        self.assertFalse(self.report(events, "--max-snapshot-runtime-p95-ms", "3000")[0])


class GalleryMeasurementTests(unittest.TestCase):
    def setUp(self):
        names = [
            "launch",
            "initialize",
            "read",
            "refresh",
            "unchanged",
            "firstTiles",
            "persist",
            "settled",
            "end",
        ]
        self.app = {
            "scenario": "S1",
            "operatingSystem": "test",
            "processID": 7,
            "finished": 10,
            "marks": {
                name: {"time": i, "cpu": i / 10, "footprint": 100 + i}
                for i, name in enumerate(names)
            },
            "peakFootprint": 200,
            "counters": {"calls": {"1": [[15, 12], [8, 34]], "15": [[20, 8]]}, "commitMs": [1.5]},
        }
        self.trace = {
            "droppedEvents": 0,
            "traceEvents": [
                {"name": name, "ph": "X", "pid": 7, "ts": time * 1e6, "dur": duration}
                for name, time, duration in [
                    ("mainActorDelay", 1, 2000),
                    ("mainActorDelay", 2, 5000),
                    ("snapshotDecode", 3, 7000),
                    ("mainActorDelay", 4, 3000),
                    ("mainActorDelay", 6, 90000),
                    ("galleryPerformanceEnd", 10, 0),
                ]
            ],
        }

    def test_window_scroll_requires_page_samples_and_a_rows_patch(self):
        marks = self.app["marks"]
        marks.update(
            layoutStart=marks["initialize"],
            sections=marks["read"],
            scrollStart=marks["firstTiles"],
            scrollEnd=marks["settled"],
        )
        self.app.update(
            scenario="windowS2", scrollPageMs=[2] * 19 + [18], rowsApplied=1, frameProbeCapped=False
        )
        metrics = performance_report.measurement(self.app, self.trace)["metrics"]
        self.assertEqual(metrics["gallery_page_p95_ms"], 2)
        self.assertEqual(metrics["layout_sections_ms"], 1000)
        self.assertEqual(metrics["main_actor_max_ms"], 90)
        for change in ({"rowsApplied": 0}, {"scrollPageMs": []}, {"frameProbeCapped": True}):
            with self.assertRaises(ValueError):
                performance_report.measurement(self.app | change, self.trace)

    def test_scroll_requires_gallery_page_timings_during_the_scroll(self):
        self.app.update(scenario="S2", setup=self.app["counters"])
        marks = self.app["marks"]
        marks.update(scrollStart=marks["settled"], scrollEnd=marks["end"])
        events = self.trace["traceEvents"]
        events.append(dict(name="mainActorDelay", ts=7.1e6, dur=1000, pid=7, ph="X"))
        events.append(dict(name="galleryPage", ts=3e6, dur=12000, pid=7, ph="X"))
        with self.assertRaisesRegex(ValueError, "gallery page"):
            performance_report.measurement(self.app, self.trace)
        events.append(dict(name="galleryPage", ts=7.5e6, dur=8000, pid=7, ph="X"))
        metrics = performance_report.measurement(self.app, self.trace)["metrics"]
        self.assertEqual(metrics["gallery_page_p95_ms"], 8)

    def test_only_delays_before_first_tiles_count_for_startup(self):
        row = performance_report.measurement(self.app, self.trace)
        self.assertEqual(row["limiter"], "snapshotDecode")
        metrics = row["metrics"]
        self.assertEqual(metrics["main_actor_p50_ms"], 3)
        self.assertEqual(metrics["main_actor_p95_ms"], 5)
        self.assertEqual(metrics["main_actor_max_ms"], 5)
        self.assertEqual(metrics["ffi_request_max_bytes"], 20)
        self.assertEqual(metrics["ffi_response_max_bytes"], 34)
        self.assertEqual(metrics["first_tiles_ms"], 5000)

    def test_missing_metric_fails_the_run(self):
        for key in ("peakFootprint", "counters"):
            with self.subTest(key=key), self.assertRaises(KeyError):
                performance_report.measurement(
                    {k: v for k, v in self.app.items() if k != key}, self.trace
                )
        del self.app["marks"]["firstTiles"]
        with self.assertRaisesRegex(ValueError, "firstTiles"):
            performance_report.measurement(self.app, self.trace)

    def test_warm_catalog_requires_unchanged_token_and_refuses_a_full_scan(self):
        marks = self.app["marks"]
        marks["fullScan"] = marks["unchanged"]
        with self.assertRaisesRegex(ValueError, "full scan"):
            performance_report.measurement(self.app, self.trace)
        del marks["unchanged"]
        self.app["scenario"] = "scan"
        performance_report.measurement(self.app, self.trace)
        del marks["persist"]
        with self.assertRaisesRegex(ValueError, "persist"):
            performance_report.measurement(self.app, self.trace)

    def test_favorite_requires_a_commit_after_setup(self):
        self.app.update(scenario="S4", setup=self.app["counters"])
        for name, time in (("favoriteStart", 7.1), ("persist", 7.4), ("favoriteEnd", 7.6)):
            self.app["marks"][name] = {"time": time, "cpu": time / 10, "footprint": 104}
        self.trace["traceEvents"].append(
            {"name": "mainActorDelay", "ts": 7.2e6, "dur": 500, "pid": 7, "ph": "X"}
        )
        row = performance_report.measurement(self.app, self.trace)
        self.assertEqual(row["metrics"]["full_commit_ms"], 1.5)
        self.app["counters"] = {**self.app["counters"], "commitMs": []}
        with self.assertRaisesRegex(ValueError, "commit"):
            performance_report.measurement(self.app, self.trace)

    def test_missing_tick_or_truncated_trace_fails_the_run(self):
        self.trace["droppedEvents"] = 1
        with self.assertRaisesRegex(ValueError, "Incomplete trace"):
            performance_report.measurement(self.app, self.trace)
        self.trace["droppedEvents"] = 0
        self.trace["traceEvents"] = self.trace["traceEvents"][-2:]
        with self.assertRaisesRegex(ValueError, "delay"):
            performance_report.measurement(self.app, self.trace)

    def test_five_runs_report_median_and_full_range(self):
        rows = []
        for peak in (200, 250, 220, 210, 240):
            self.app["peakFootprint"] = peak
            rows.append(performance_report.measurement(self.app, self.trace))
        summary = performance_report.distribution(rows)
        self.assertEqual(summary["runs"], 5)
        self.assertEqual(
            summary["metrics"]["peak_phys_footprint_bytes"],
            {"min": 200, "median": 220, "max": 250, "spread": 50},
        )
