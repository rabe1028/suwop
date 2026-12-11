"""Real Xcode JSON fixtures and fail-closed partial-lane/union counterexamples."""

import contextlib
import copy
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts.vrt import vrt
from scripts.vrt import vrt_lanes as lanes
from scripts.vrt import vrt_test_inventory as inventory

FIXTURES = Path(__file__).parents[1] / "fixtures/vrt26"
FLOW_TEST = "SuwopVRTUI/FlowReviewRunner/testPlan"
FIXTURE_ENVIRONMENT = vrt.CONFIG | {
    "xcode": "26.4.1",
    "xcode_build": "17E202",
    "runtime": "com.apple.CoreSimulator.SimRuntime.iOS-26-4",
    "runtime_version": "26.4.1",
    "runtime_build": "23E254a",
}


class LocalEnvironmentTests(unittest.TestCase):
    def test_local_report_records_the_pinned_environment(self):
        with tempfile.TemporaryDirectory() as directory:
            artifacts = Path(directory)
            (artifacts / "stages.tsv").touch()
            with patch.object(vrt, "hashes", return_value={}):
                vrt.finish(artifacts, "0", "1", "simulator")
            environment = json.loads((artifacts / "report.json").read_text())["environment"]
        self.assertEqual(environment, vrt.CONFIG)


class InventoryTests(unittest.TestCase):
    def setUp(self):
        self.tests = json.loads((FIXTURES / "tests.json").read_text())
        self.summary = json.loads((FIXTURES / "summary.json").read_text())

    def parsed(self):
        return inventory.executed_inventory(self.tests, self.summary, FIXTURE_ENVIRONMENT)

    def test_real_completed_bundle_inventory_keeps_all_ids_and_runtime_warnings(self):
        result = self.parsed()
        self.assertEqual(
            {key: len(value) for key, value in result.items()}, {"SuwopVRT": 168, "SuwopVRTUI": 61}
        )
        self.assertIn(
            "SuwopVRTUI/EditorUITests/testSliderUndoRedoFilterAndConfirmedDraft",
            result["SuwopVRTUI"],
        )

    def test_skipped_failed_unknown_and_duplicate_case_never_pass(self):
        bundle = self.tests["testNodes"][0]["children"][0]
        case = bundle["children"][0]["children"][0]
        for status in ("Skipped", "Failed", "Expected Failure", "Not Run", "Unknown"):
            with self.subTest(status=status):
                case["result"] = status
                with self.assertRaises(ValueError):
                    self.parsed()
        case["result"] = "Passed"
        bundle["children"][0]["children"].append(copy.deepcopy(case))
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            self.parsed()

    def test_repetition_unknown_schema_missing_device_and_wrong_runtime_fail(self):
        original = copy.deepcopy(self.tests)
        for mutate in (
            lambda: self.tests["testNodes"][0]["children"][0].update(nodeType="Repetition"),
            lambda: self.tests.update(devices=[]),
            lambda: self.tests["devices"][0].update(osVersion="changed"),
        ):
            self.tests = copy.deepcopy(original)
            mutate()
            with self.assertRaises(ValueError):
                self.parsed()

    def test_summary_skip_zero_count_and_incomplete_time_are_not_completion(self):
        original = copy.deepcopy(self.summary)
        for field, value in (
            ("skippedTests", 1),
            ("totalTestCount", 0),
            ("finishTime", 0),
            ("result", "Failed"),
        ):
            self.summary = {**original, field: value}
            with self.assertRaises(ValueError):
                self.parsed()

    def test_normalized_inventory_requires_both_bundles_nonempty_and_unique_ids(self):
        groups = self.parsed()
        inventory.registered_inventory({"schema_version": 1, "bundles": groups})
        for groups in ({}, {"SuwopVRT": []}, {"SuwopVRT": ["x"], "SuwopVRTUI": ["x"]}):
            with self.assertRaises(ValueError):
                inventory.registered_inventory({"schema_version": 1, "bundles": groups})

    def test_real_unfiltered_enumeration_matches_complete_actual_bundle_ids(self):
        raw = json.loads((FIXTURES / "enumeration.json").read_text())
        self.assertEqual(inventory.enumerate_inventory(raw), self.parsed())

    def test_ui_target_enumeration_rejects_missing_ui_or_unexpected_host_bundle(self):
        full = json.loads((FIXTURES / "enumeration.json").read_text())
        ui = copy.deepcopy(full)
        plan = ui["values"][0]
        plan["enabledTests"] = [
            row for row in plan["enabledTests"] if row["identifier"].startswith("SuwopVRTUI/")
        ]
        self.assertEqual(
            inventory.enumerate_inventory(ui, bundles=inventory.UI_BUNDLES),
            {"SuwopVRTUI": self.parsed()["SuwopVRTUI"]},
        )
        with self.assertRaises(ValueError):
            inventory.enumerate_inventory(ui)
        with self.assertRaises(ValueError):
            inventory.enumerate_inventory(full, bundles=inventory.UI_BUNDLES)
        plan["enabledTests"].clear()
        with self.assertRaises(ValueError):
            inventory.enumerate_inventory(ui, bundles=inventory.UI_BUNDLES)

    def test_enumeration_errors_disabled_duplicate_parameterized_and_partial_plan_fail(self):
        original = json.loads((FIXTURES / "enumeration.json").read_text())
        for mutation in (
            "errors",
            "disabled",
            "duplicate",
            "parameterized",
            "bundle",
            "empty",
            "plan",
            "multiple",
            "schema",
        ):
            raw = copy.deepcopy(original)
            plan = raw["values"][0]
            if mutation == "errors":
                raw["errors"] = ["Enumeration failed"]
            elif mutation == "disabled":
                plan["disabledTests"] = plan["enabledTests"][:1]
            elif mutation == "duplicate":
                plan["enabledTests"].extend(plan["enabledTests"][:1])
            elif mutation in {"parameterized", "bundle"}:
                plan["enabledTests"][0]["identifier"] = (
                    "SuwopVRT/Class/testMethod(argument:)"
                    if mutation == "parameterized"
                    else "OtherBundle/Class/testMethod()"
                )
            elif mutation == "empty":
                plan["enabledTests"] = [
                    e for e in plan["enabledTests"] if e["identifier"].startswith("SuwopVRT/")
                ]
            elif mutation == "plan":
                plan["testPlan"] = "OtherPlan"
            elif mutation == "multiple":
                raw["values"].append(copy.deepcopy(plan))
            else:
                raw["unknown"] = True
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                inventory.enumerate_inventory(raw)


def on_pinned_runtime(tests, summary):
    pinned = {
        "osVersion": vrt.CONFIG["runtime_version"],
        "osBuildNumber": vrt.CONFIG["runtime_build"],
    }
    tests["devices"][0].update(pinned)
    for configuration in summary["devicesAndConfigurations"]:
        configuration["device"].update(pinned)
    return tests, summary


class LaneTests(unittest.TestCase):
    def setUp(self):
        self.tests, self.summary = on_pinned_runtime(
            json.loads((FIXTURES / "tests.json").read_text()),
            json.loads((FIXTURES / "summary.json").read_text()),
        )
        self.registered = inventory.executed_inventory(self.tests, self.summary, vrt.CONFIG)
        self.bound = {
            "head": "a" * 40,
            "source": "b" * 64,
            "run_id": "123",
            "attempt": "1",
            "products_artifact_id": "456",
            "environment": vrt.CONFIG,
            "profile_sha256": "c" * 64,
            "comparator_sha256": "d" * 64,
            "baselines": dict.fromkeys((n + ".png" for n in vrt.SCREENS), "e" * 64),
        }

    def selected(self, scope):
        if scope == "host-snapshots":
            return self.registered["SuwopVRT"]
        return lanes.ui_selection(self.registered["SuwopVRTUI"], scope)

    def report(self, scope):
        host = scope == "host-snapshots"
        evidence = (
            {"registered": copy.deepcopy(self.registered)}
            if host
            else {"plan": lanes.lane_plan(scope)}
        )
        return {
            "schema_version": 1,
            "scope": scope,
            "full_suite_passed": False,
            "record": False,
            "lane_passed": True,
            "identity": copy.deepcopy(self.bound),
            "stages": [
                [name, "1", "0"] for name in sorted(lanes.STAGES if host else lanes.UI_STAGES)
            ],
            "evidence": {
                **evidence,
                "executed": {lanes.SCOPES[scope]: self.selected(scope)},
                "screens": sorted(vrt.SCREENS if host else []),
            },
        }

    def write_ui_lane(self, artifacts, scope, executed_scope=None):
        plan = lanes.lane_plan(scope)
        for name, key in (("only-testing.txt", "only"), ("skip-testing.txt", "skip")):
            (artifacts / name).write_text("".join(f"{item}\n" for item in plan[key]))
        selected = self.selected(executed_scope or scope)
        tests, summary = self.restricted("SuwopVRTUI", selected)
        summary.update(passedTests=len(selected), totalTestCount=len(selected))
        summary["devicesAndConfigurations"][0]["passedTests"] = len(selected)
        lanes.write(artifacts / "test-inventory.log", tests)
        lanes.write(artifacts / "test-summary.log", summary)

    def restricted(self, bundle, selected):
        """Raw results containing exactly the selected cases of one bundle."""
        tests, summary = copy.deepcopy(self.tests), copy.deepcopy(self.summary)

        def keep(node):
            if node.get("nodeType") == "Test Case":
                parts = node["nodeIdentifierURL"].split("/")
                return "/".join(parts[-3:]) in selected
            node["children"] = [child for child in node.get("children", []) if keep(child)]
            return bool(node["children"])

        tests["testNodes"][0]["children"] = [
            n for n in tests["testNodes"][0]["children"] if n["name"] == bundle and keep(n)
        ]
        return tests, summary

    def test_host_workers_cover_whole_classes_on_distinct_devices(self):
        with tempfile.TemporaryDirectory() as temporary:
            artifacts = Path(temporary)
            taken = set()
            for index, (name, selected) in enumerate(
                zip(lanes.HOST_WORKERS, lanes.host_worker_selection(self.registered), strict=True)
            ):
                classes = {test.split("/")[1] for test in selected}
                self.assertFalse(taken & classes)
                if index > 0:
                    self.assertFalse(classes & lanes.SNAPSHOT_CLASSES)
                taken |= classes
                worker = artifacts / name
                worker.mkdir()
                (worker / "only-testing.txt").write_text("".join(f"{test}\n" for test in selected))
                tests, summary = self.restricted("SuwopVRT", selected)
                summary.update(passedTests=len(selected), totalTestCount=len(selected))
                stats = summary["devicesAndConfigurations"][0]
                stats.update(passedTests=len(selected))
                stats["device"]["deviceId"] = f"device-{index}"
                tests["devices"][0]["deviceId"] = f"device-{index}"
                lanes.write(worker / "test-inventory.log", tests)
                lanes.write(worker / "test-summary.log", summary)
                profile = ("verify-profile.log", "second-profile.json")[index]
                lanes.write(artifacts / profile, {"udid": f"device-{index}", "ok": True})
            self.assertEqual(
                lanes.host_worker_results(artifacts, "host-snapshots", self.registered),
                {"SuwopVRT": self.registered["SuwopVRT"]},
            )
            profile = artifacts / "second-profile.json"
            for value in ({"udid": "device-0", "ok": True}, {"udid": "device-1", "ok": False}):
                lanes.write(profile, value)
                with self.assertRaisesRegex(ValueError, "its verified simulator"):
                    lanes.host_worker_results(artifacts, "host-snapshots", self.registered)
            lanes.write(profile, {"udid": "device-1", "ok": True})
            second = artifacts / lanes.HOST_WORKERS[1]
            for filename in ("new-screen-actual.png", "new-screen-diff.png"):
                misplaced = second / filename
                misplaced.touch()
                with self.assertRaisesRegex(ValueError, "primary simulator"):
                    lanes.host_worker_results(artifacts, "host-snapshots", self.registered)
                misplaced.unlink()
            (second / "only-testing.txt").write_text("SuwopVRT/Missing/testNoSuchCase\n")
            with self.assertRaisesRegex(ValueError, "wrong test IDs"):
                lanes.host_worker_results(artifacts, "host-snapshots", self.registered)
            second.rename(artifacts / "missing")
            with self.assertRaisesRegex(ValueError, "Missing or extra host worker"):
                lanes.host_worker_results(artifacts, "host-snapshots", self.registered)

    def test_malformed_first_worker_does_not_hide_a_failed_case_in_the_second(self):
        case = {
            "nodeType": "Test Case",
            "nodeIdentifier": "VisualRegressionTests/testFailed()",
            "nodeIdentifierURL": "test://com.apple.xcode/Suwop/SuwopVRT/VisualRegressionTests/testFailed",
            "result": "Failed",
        }
        suite = {"nodeType": "Unit test bundle", "name": "SuwopVRT", "children": [case]}
        usable = {"testNodes": [{"nodeType": "Test Plan", "children": [suite]}]}
        raw = iter([{"testNodes": None}, usable])

        def extract_result(_command, *, stdout, **_kwargs):
            stdout.write(json.dumps(next(raw)).encode())

        with tempfile.TemporaryDirectory() as temporary:
            artifacts = Path(temporary)
            for name in lanes.HOST_WORKERS:
                (artifacts / name / "Tests.xcresult").mkdir(parents=True)
            output, diagnostics = io.StringIO(), io.StringIO()
            with (
                patch.object(lanes.subprocess, "run", side_effect=extract_result),
                contextlib.redirect_stdout(output),
                contextlib.redirect_stderr(diagnostics),
            ):
                lanes.report_compare_failure(artifacts, "")
        self.assertIn("SuwopVRT/VisualRegressionTests/testFailed", output.getvalue())
        self.assertIn("host-worker-1", diagnostics.getvalue())

    def ui_scopes(self):
        return [scope for scope in lanes.SCOPES if scope != "host-snapshots"]

    def test_ui_selection_is_an_exact_disjoint_cover_with_new_and_deleted_tests(self):
        measured = sorted(lanes.durations())
        pinned_new = [f"SuwopVRTUI/{name}/testNewlyAdded" for name in lanes.PINNED_UI_CLASSES]
        unmeasured = "SuwopVRTUI/BrandNewUITests/testNew"
        deleted = measured.pop(0)
        registered = sorted([*measured, unmeasured, *pinned_new])
        shards = {scope: lanes.ui_selection(registered, scope) for scope in self.ui_scopes()}
        self.assertEqual(sorted(t for shard in shards.values() for t in shard), registered)
        self.assertEqual(
            sum(len(shard) for shard in shards.values()),
            len({t for s in shards.values() for t in s}),
        )
        for test, scope in zip(pinned_new, ("ui-1", "ui-2"), strict=False):
            self.assertIn(test, shards[scope])
        for name, index in lanes.PINNED_UI_CLASSES.items():
            owned = shards[f"ui-{index + 1}"]
            others = [t for scope, shard in shards.items() for t in shard if shard is not owned]
            self.assertFalse(any(t.split("/")[1] == name for t in others))
        self.assertIn(unmeasured, shards[f"ui-{lanes.UI_SHARDS}"])
        self.assertNotIn(deleted, registered)
        with self.assertRaises(ValueError):
            lanes.ui_selection(registered, "host-snapshots")

    def test_last_ui_plan_owns_the_remainder_and_skips_every_earlier_selection(self):
        plans = lanes.ui_plans()
        self.assertEqual(len(plans), lanes.UI_SHARDS)
        self.assertTrue(all(plan["only"] and plan["skip"] == [] for plan in plans[:-1]))
        self.assertEqual(
            plans[-1],
            {
                "only": ["SuwopVRTUI"],
                "skip": sorted(
                    {
                        "SuwopVRTUI/FlowReviewRunner",
                        *(item for plan in plans[:-1] for item in plan["only"]),
                    }
                ),
            },
        )

    def test_registered_flow_runner_is_excluded_from_ui_shard_selection(self):
        raw = json.loads((FIXTURES / "enumeration.json").read_text())
        raw["values"][0]["enabledTests"].append({"identifier": FLOW_TEST + "()"})
        registered = inventory.enumerate_inventory(raw)["SuwopVRTUI"]
        self.assertIn(FLOW_TEST, registered)
        with patch.object(lanes, "durations", return_value={**lanes.durations(), FLOW_TEST: 500}):
            for scope in self.ui_scopes():
                with self.subTest(scope=scope):
                    self.assertNotIn(FLOW_TEST, lanes.ui_selection(registered, scope))
                    self.assertNotIn(FLOW_TEST, lanes.lane_plan(scope)["only"])

    def test_aggregate_keeps_registered_runner_but_requires_only_ordinary_ui_tests(self):
        reports = self.reports()
        reports["host-snapshots"]["evidence"]["registered"]["SuwopVRTUI"].append(FLOW_TEST)
        combined = self.aggregate(list(reports.values()))
        self.assertTrue(combined["passed"])
        self.assertIn(FLOW_TEST, combined["registered"]["SuwopVRTUI"])
        reports["ui-3"]["evidence"]["executed"]["SuwopVRTUI"].append(FLOW_TEST)
        with self.assertRaisesRegex(ValueError, "Wrong lane IDs"):
            self.aggregate(list(reports.values()))

    def test_ui_validation_does_not_accept_execution_of_the_flow_runner(self):
        with tempfile.TemporaryDirectory() as temp:
            artifacts = Path(temp)
            self.write_ui_lane(artifacts, "ui-3")
            lanes.validate_lane(artifacts, "ui-3", self.bound, self.bound)
            tests = lanes.read(artifacts / "test-inventory.log")
            summary = lanes.read(artifacts / "test-summary.log")
            tests["testNodes"][0]["children"][0]["children"].append(
                {
                    "nodeType": "Test Suite",
                    "result": "Passed",
                    "children": [
                        {
                            "nodeType": "Test Case",
                            "nodeIdentifier": "FlowReviewRunner/testPlan()",
                            "nodeIdentifierURL": f"test://com.apple.xcode/Suwop/{FLOW_TEST}",
                            "result": "Passed",
                        }
                    ],
                }
            )
            summary["passedTests"] += 1
            summary["totalTestCount"] += 1
            summary["devicesAndConfigurations"][0]["passedTests"] += 1
            lanes.write(artifacts / "test-inventory.log", tests)
            lanes.write(artifacts / "test-summary.log", summary)
            with self.assertRaisesRegex(ValueError, "complete lane selection"):
                lanes.validate_lane(artifacts, "ui-3", self.bound, self.bound)

    def test_pinned_ui_class_on_the_remainder_shard_is_rejected(self):
        with (
            patch.object(lanes, "PINNED_UI_CLASSES", {"OrganizationUITests": lanes.UI_SHARDS - 1}),
            self.assertRaisesRegex(ValueError, "remainder shard"),
        ):
            lanes.ui_plans()

    def test_ui_lane_executing_another_shards_test_is_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            artifacts = Path(temp)
            self.write_ui_lane(artifacts, "ui-1", executed_scope="ui-2")
            with self.assertRaisesRegex(ValueError, "complete lane selection"):
                lanes.validate_lane(artifacts, "ui-1", self.bound, self.bound)

    def test_ui_lane_with_plan_files_differing_from_the_plan_is_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            artifacts = Path(temp)
            self.write_ui_lane(artifacts, "ui-1")
            self.assertEqual(
                lanes.validate_lane(artifacts, "ui-1", self.bound, self.bound)["plan"],
                lanes.lane_plan("ui-1"),
            )
            for name in ("only-testing.txt", "skip-testing.txt"):
                original = (artifacts / name).read_text()
                (artifacts / name).write_text(original + "SuwopVRTUI/Extra\n")
                with self.assertRaisesRegex(ValueError, "UI plan"):
                    lanes.validate_lane(artifacts, "ui-1", self.bound, self.bound)
                (artifacts / name).write_text(original)

    def test_ui_lane_executing_nothing_is_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            artifacts = Path(temp)
            self.write_ui_lane(artifacts, "ui-1")
            tests, summary = self.restricted("SuwopVRTUI", [])
            summary.update(passedTests=0, totalTestCount=0)
            lanes.write(artifacts / "test-inventory.log", tests)
            lanes.write(artifacts / "test-summary.log", summary)
            with self.assertRaises(ValueError):
                lanes.validate_lane(artifacts, "ui-1", self.bound, self.bound)

    def aggregate(self, reports, matrix="success"):
        return lanes.aggregate(
            reports, "a" * 40, "123", "1", matrix, dict.fromkeys(lanes.SCOPES, "1")
        )

    def reports(self):
        return {scope: self.report(scope) for scope in lanes.SCOPES}

    def test_exact_partial_lanes_form_union_only_with_successful_photokit_matrix(self):
        reports = list(self.reports().values())
        self.assertTrue(self.aggregate(reports)["passed"])
        self.assertTrue(all(report["full_suite_passed"] is False for report in reports))
        for status in ("failure", "cancelled", "skipped", ""):
            with self.assertRaises(ValueError):
                self.aggregate(reports, status)

    def test_ui_lane_must_execute_exactly_its_share_of_the_host_enumeration(self):
        reports = self.reports()
        reports["host-snapshots"]["evidence"]["registered"]["SuwopVRTUI"].append(
            "SuwopVRTUI/BrandNewUITests/testNew"
        )
        with self.assertRaisesRegex(ValueError, "Wrong lane IDs"):
            self.aggregate(list(reports.values()))
        reports = self.reports()
        reports["ui-1"]["evidence"]["executed"]["SuwopVRTUI"] = reports["ui-2"]["evidence"][
            "executed"
        ]["SuwopVRTUI"]
        with self.assertRaisesRegex(ValueError, "Wrong lane IDs"):
            self.aggregate(list(reports.values()))

    def test_ui_evidence_plan_must_match_the_committed_plan(self):
        reports = self.reports()
        reports["ui-1"]["evidence"]["plan"]["only"] = ["SuwopVRTUI/Other"]
        with self.assertRaisesRegex(ValueError, "UI plan differs"):
            self.aggregate(list(reports.values()))

    def test_stage_sets_are_per_scope(self):
        reports = self.reports()
        reports["ui-1"]["stages"].append(["enumerate", "1", "0"])
        with self.assertRaisesRegex(ValueError, "Missing/duplicate stages"):
            self.aggregate(list(reports.values()))
        reports = self.reports()
        reports["host-snapshots"]["stages"] = [
            row for row in reports["host-snapshots"]["stages"] if row[0] != "enumerate"
        ]
        with self.assertRaisesRegex(ValueError, "Missing/duplicate stages"):
            self.aggregate(list(reports.values()))

    def test_missing_duplicate_unknown_and_legacy_full_pass_are_rejected(self):
        lanes_ = self.reports()
        host, ui = lanes_["host-snapshots"], lanes_["ui-1"]
        shards = [lanes_[scope] for scope in lanes.SCOPES if scope != "host-snapshots"]
        for reports in (
            [host],
            [host, host],
            [host, *shards[:-1]],
            [host, *shards, ui],
            [host, *shards[:-1], ui],
            [host, *shards[:-1], {"passed": True}],
            [],
        ):
            with self.assertRaises(ValueError):
                self.aggregate(reports)

    def test_stale_head_run_attempt_and_source_environment_baseline_drift_fail(self):
        for field in self.bound:
            reports = self.reports()
            reports["ui-2"]["identity"][field] = "changed"
            with self.subTest(field=field), self.assertRaises((ValueError, TypeError)):
                self.aggregate(list(reports.values()))

    def test_partial_rerun_resolves_only_the_latest_successful_jobs_and_live_artifacts(self):
        ui_2 = "iOS UI 2"
        suites_and_names = [
            ("vrt-ci-host", "VRT + PhotoKit"),
            ("vrt-ci-ui-1", "iOS UI 1"),
            ("vrt-ci-ui-2", ui_2),
            ("vrt-ci-ui-3", "iOS UI 3"),
            ("vrt-ci-ui-2", ui_2),
        ]
        jobs, artifacts = [], []
        for index, (suite, job_name) in enumerate(suites_and_names, start=1):
            attempt = 2 if index == len(suites_and_names) else 1
            timestamp = f"2026-11-29T0{attempt}:00:"
            jobs.append(
                {
                    "name": job_name,
                    "run_id": 123,
                    "run_attempt": attempt,
                    "status": "completed",
                    "conclusion": "success",
                    "created_at": timestamp + "00Z",
                    "started_at": timestamp + "02Z",
                    "completed_at": timestamp + "59Z",
                }
            )
            artifacts.append(
                {
                    "name": f"{suite}-{'a' * 40}-123-{attempt}",
                    "id": index,
                    "expired": False,
                }
            )
        # GitHub carries completed jobs into a new attempt with new IDs,
        # but keeps the original start/end timestamps for that old execution.
        inherited = [
            {**job, "run_attempt": 2, "created_at": "2026-11-29T02:00:00Z"}
            for job in jobs
            if job["run_attempt"] == 1 and job["name"] != ui_2
        ]
        attempts, selected = lanes.lane_sources(
            [*inherited, *jobs], artifacts, "a" * 40, "123", "2"
        )
        self.assertEqual(attempts, {"host-snapshots": "1", "ui-1": "1", "ui-2": "2", "ui-3": "1"})
        self.assertEqual(selected, ["1", "2", "5", "4"])

        for outcome in ("failure", "cancelled", "skipped"):
            failed = [*inherited, *jobs[:-1], {**jobs[-1], "conclusion": outcome}]
            with (
                self.subTest(outcome=outcome),
                self.assertRaisesRegex(ValueError, "did not succeed"),
            ):
                lanes.lane_sources(failed, artifacts, "a" * 40, "123", "2")
        for unavailable in (artifacts[:-1], [*artifacts[:-1], {**artifacts[-1], "expired": True}]):
            with self.assertRaisesRegex(ValueError, "expired lane artifact"):
                lanes.lane_sources(jobs, unavailable, "a" * 40, "123", "2")

    def test_resolve_inventory_requires_every_unique_record_from_a_consistent_snapshot(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "inventory.json"
            for kind in ("jobs", "artifacts"):
                first = {"total_count": 2, kind: [{"id": 1}]}
                second = {"total_count": 2, kind: [{"id": 2}]}
                lanes.write(path, [first, second])
                self.assertEqual(lanes.resolve_inventory(path, kind), [{"id": 1}, {"id": 2}])
                for pages in ([first], [first, first], [{**first, "total_count": 1}, second]):
                    lanes.write(path, pages)
                    with self.assertRaisesRegex(ValueError, f"Incomplete simulator {kind}"):
                        lanes.resolve_inventory(path, kind)

    def test_first_attempt_requires_exact_lane_artifacts_without_a_job_inventory(self):
        head = "a" * 40
        artifacts = [
            {"name": f"vrt-ci-{suite}-{head}-123-1", "id": number, "expired": False}
            for number, suite in enumerate(("host", "ui-1", "ui-2", "ui-3"), start=1)
        ]
        attempts, selected = lanes.lane_sources(None, artifacts, head, "123", "1")
        self.assertEqual(attempts, dict.fromkeys(lanes.SCOPES, "1"))
        self.assertEqual(selected, ["1", "2", "3", "4"])
        for name in (
            f"vrt-ci-ui-3-{head}-123-2",
            f"vrt-ci-ui-3-{head}-124-1",
            f"vrt-ci-ui-3-{'b' * 40}-123-1",
        ):
            with (
                self.subTest(name=name),
                self.assertRaisesRegex(ValueError, "expired lane artifact"),
            ):
                lanes.lane_sources(
                    None, [*artifacts[:-1], {**artifacts[-1], "name": name}], head, "123", "1"
                )
        for invalid in (
            artifacts[:-1],
            [*artifacts, artifacts[-1]],
            [*artifacts[:-1], {**artifacts[-1], "expired": True}],
        ):
            with self.assertRaisesRegex(ValueError, "expired lane artifact"):
                lanes.lane_sources(None, invalid, head, "123", "1")
        with self.assertRaisesRegex(ValueError, "Duplicate lane artifact IDs"):
            lanes.lane_sources(
                None, [*artifacts[:-1], {**artifacts[-1], "id": 1}], head, "123", "1"
            )
        with self.assertRaisesRegex(ValueError, "requires the simulator job inventory"):
            lanes.lane_sources(None, artifacts, head, "123", "2")

    def test_wrong_ids_with_equal_counts_dropped_new_tests_and_ui_screen_claim_fail(self):
        for mutation in ("id", "registered", "screens", "record", "partial", "status", "stage"):
            reports = self.reports()
            host, ui = reports["host-snapshots"], reports["ui-1"]
            if mutation == "id":
                ui["evidence"]["executed"]["SuwopVRTUI"][0] += "wrong"
            elif mutation == "registered":
                host["evidence"]["registered"]["SuwopVRT"].append("SuwopVRT/New/test")
            elif mutation == "screens":
                ui["evidence"]["screens"] = host["evidence"]["screens"]
            elif mutation == "stage":
                ui["stages"].pop()
            else:
                ui[
                    {"record": "record", "partial": "full_suite_passed", "status": "lane_passed"}[
                        mutation
                    ]
                ] = mutation != "status"
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                self.aggregate(list(reports.values()))

    def test_duplicate_failed_and_missing_stage_are_rejected(self):
        stages = self.report("ui-1")["stages"]
        for values in (stages[:-1], stages + stages[:1], [["compare", "1", "65"]]):
            with self.assertRaises(ValueError):
                lanes.validate_stages(values, "ui-1", final=True)

    def test_actual_cli_revalidates_raw_artifact_layout_and_current_checkout(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            environment = {
                **os.environ,
                "GITHUB_RUN_ID": "123",
                "GITHUB_RUN_ATTEMPT": "2",
                "SUWOP_SIMULATOR_ARTIFACT_ID": "456",
            }
            environment["GITHUB_SHA"] = lanes.verify.capture(["git", "rev-parse", "HEAD"], vrt.ROOT)
            with patch.dict(os.environ, environment, clear=True):
                self.bound = lanes.identity(vrt.ROOT)
            attempts = dict.fromkeys(lanes.SCOPES, "1") | {"ui-2": "2"}
            lanes.write(folder / "attempts.json", attempts)
            for scope, bundle in lanes.SCOPES.items():
                artifacts = folder / scope / "DerivedData/VRTArtifacts/completed"
                artifacts.mkdir(parents=True)
                tests, summary = self.restricted(bundle, self.selected(scope))
                count = len(self.selected(scope))
                summary.update(passedTests=count, totalTestCount=count)
                summary["devicesAndConfigurations"][0]["passedTests"] = count
                report = self.report(scope)
                report["identity"]["attempt"] = attempts[scope]
                for name in report["evidence"]["screens"]:
                    (artifacts / (name + "-actual.png")).touch()
                for name, value in {
                    "lane-report.json": report,
                    "before.json": report["identity"],
                    "registered-tests.json": {"schema_version": 1, "bundles": self.registered},
                    "test-inventory.log": tests,
                    "test-summary.log": summary,
                }.items():
                    lanes.write(artifacts / name, value)
                if scope != "host-snapshots":
                    plan = lanes.lane_plan(scope)
                    for name, key in (("only-testing.txt", "only"), ("skip-testing.txt", "skip")):
                        (artifacts / name).write_text("".join(f"{item}\n" for item in plan[key]))
                (artifacts / "shutdown.log").write_text("owned shutdown completed\n")
                (artifacts / "stages.tsv").write_text(
                    "".join("\t".join(row) + "\n" for row in report["stages"])
                )
            command = [
                sys.executable,
                "-B",
                "-m",
                "scripts.vrt.vrt_lanes",
                "aggregate",
                str(folder),
                self.bound["head"],
                "123",
                "2",
                "success",
                str(folder / "attempts.json"),
            ]
            result = subprocess.run(  # noqa: S603 - fixed local Python/helper, temporary fixture paths
                command, cwd=vrt.ROOT, env=environment, capture_output=True
            )
            self.assertEqual(result.returncode, 0, result.stderr.decode())
            self.assertTrue(lanes.read(folder / "aggregate.json")["passed"])
            self.assertEqual(lanes.read(folder / "aggregate.json")["lane_attempts"], attempts)
            # A plausible report cannot conceal stale raw result identity or a missing lane.
            raw = folder / "ui-1/DerivedData/VRTArtifacts/completed/before.json"
            lanes.write(raw, {**self.bound, "attempt": "previous"})
            result = subprocess.run(  # noqa: S603 - fixed local Python/helper, temporary fixture paths
                command, cwd=vrt.ROOT, env=environment, capture_output=True
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(b"changed during lane", result.stderr)
            self.assertFalse((folder / "aggregate.json").exists())

    def test_raw_result_not_screens_alone_must_prove_selected_bundle_pass(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            bundle = "SuwopVRT"
            tests = copy.deepcopy(self.tests)
            tests["testNodes"][0]["children"] = [
                n for n in tests["testNodes"][0]["children"] if n["name"] == bundle
            ]
            summary = copy.deepcopy(self.summary)
            count = len(self.registered[bundle])
            summary.update(passedTests=count, totalTestCount=count)
            summary["devicesAndConfigurations"][0]["passedTests"] = count
            for name in vrt.SCREENS:
                (folder / (name + "-actual.png")).touch()
            lanes.write(
                folder / "registered-tests.json", {"schema_version": 1, "bundles": self.registered}
            )
            lanes.write(folder / "test-inventory.log", tests)
            lanes.write(folder / "test-summary.log", summary)
            self.assertEqual(
                lanes.validate_lane(folder, "host-snapshots", self.bound, self.bound)["screens"],
                sorted(vrt.SCREENS),
            )
            tests["testNodes"][0]["children"][0]["children"][0]["children"][0]["result"] = "Failed"
            lanes.write(folder / "test-inventory.log", tests)
            with self.assertRaises(ValueError):
                lanes.validate_lane(folder, "host-snapshots", self.bound, self.bound)


if __name__ == "__main__":
    unittest.main()
