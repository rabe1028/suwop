"""Source-bound partial VRT lane reports; only their exact union is complete CI VRT."""

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

import verify
import vrt
from actions_jobs import carried_job
from vrt_test_inventory import (
    BUNDLES,
    UI_BUNDLES,
    enumerate_inventory,
    executed_inventory,
    failed_identifiers,
    registered_inventory,
    require,
)

UI_SHARDS = 3
# Keep each organization/selection acceptance class together in one owned lane.
# Other tests continue to balance against their estimated load; no runner changes.
PINNED_UI_CLASSES = {"OrganizationUITests": 0, "GallerySelectionUITests": 1}
SCOPES = {
    "host-snapshots": "SuwopVRT",
    **{f"ui-{index}": "SuwopVRTUI" for index in range(1, UI_SHARDS + 1)},
}
# The Actions jobs API exposes the expanded names from ci.yml.
LANE_JOB_NAMES = {
    "host-snapshots": "VRT + PhotoKit",
    **{f"ui-{index}": f"iOS UI {index}" for index in range(1, UI_SHARDS + 1)},
}
DURATIONS = vrt.ROOT / "VRT/ui-test-durations.json"
HOST_DURATIONS = vrt.ROOT / "VRT/host-test-durations.json"
AUDITED_UI_PLAN = vrt.ROOT / "VRT/ui-worker-plan-17.json"
AUDITED_UI_PLAN_SHA256 = "58f30149deca9f663feebc814a7afd6fdd3e1fcf1c981c0e94808a9517e4c70e"
SNAPSHOT_CLASSES = {
    "VisualRegressionTests",
    "ImmichArchiveScreensTests",
    "ImmichVisibilityScreensTests",
}
HOST_WORKERS = ("host-worker-1", "host-worker-2")
UI_WORKERS = ("ui-worker-1", "ui-worker-2")
# These fixture routes keep state in the test app, or use a unique temp file in
# the Editor fixture. New methods keep their entire class on the primary device
# until their state and system-service dependencies have been checked.
INDEPENDENT_UI_CASES = {
    "EditCopyUITests": {"testExcludeCategoriesAndCopyOnlyGeometry"},
    "EditorUITests": {
        "testCancelClosesWithoutReturningADraft",
        "testSliderUndoRedoFilterAndConfirmedDraft",
    },
    "ImmichLiveKeepConfirmationUITests": {
        "testAX3FullPhysicalBatchRemainsScrollableWithStableActions",
        "testFullPhysicalBatchRemainsScrollableWithStableActions",
    },
    "ImmichLivePlacementConfirmationUITests": {
        "testAX3FullPhysicalBatchRemainsScrollableWithStableActions",
        "testFullPhysicalBatchRemainsScrollableWithStableActions",
    },
    "LivePlacementCleanupUITests": {
        "testAX3RetryForwardsOnlyRetainedCaptureAndNeverPromisesWriteResume",
        "testRetryForwardsOnlyRetainedCaptureAndNeverPromisesWriteResume",
    },
    "LivePlacementHistoryUITests": {
        "testAX3HistoryAndOrdinaryActionsRemainReachable",
        "testAX3NewIntentDraftIncludesEveryPhysicalResourceAfterDismissal",
        "testAX3OutsidePINCanExplicitlyStopRead",
        "testAX3OutsidePINShowsOnlyGenericDiscoveryThenFreshProof",
        "testHistoryDistinguishesUnknownFromCurrentAndSelectsExactKeepTargets",
        "testNewIntentDraftIncludesEveryPhysicalResourceAfterDismissal",
        "testOutsidePINCanExplicitlyStopRead",
        "testOutsidePINShowsOnlyGenericDiscoveryThenFreshProof",
    },
}
STAGES = {
    "begin",
    "slim",
    "verify-profile",
    "memory",
    "products",
    "enumerate",
    "inventory",
    "select",
    "compare",
    "test-inventory",
    "test-summary",
    "lane-validation",
}


def read(path):
    return json.loads(path.read_text())


def write(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def lane_inventory(data, scope):
    require(scope in SCOPES, "Unknown lane")
    # Older UI artifacts include the complete plan. Keep validating both
    # bundles when those artifacts are replayed against the full host inventory.
    ui_only = scope != "host-snapshots" and set(data.get("bundles", {})) == UI_BUNDLES
    return registered_inventory(data, bundles=UI_BUNDLES if ui_only else BUNDLES)


def requested_ui_plan():
    name = os.environ.get("SUWOP_VRT_UI_PLAN")
    workers = os.environ.get("SUWOP_VRT_UI_WORKERS") or "1"
    if not name:
        require(workers == "1", "Two UI workers require the audited VRT UI plan")
        return None
    require(name == "audited-17", "Unknown VRT UI plan")
    require(workers in ("1", "2"), "Audited VRT UI plan requires one or two workers")
    return {"sha256": AUDITED_UI_PLAN_SHA256, "workers": int(workers)}


def identity(root):
    head = verify.capture(["git", "rev-parse", "HEAD"], root)
    expected = os.environ.get("GITHUB_SHA", head)
    require(head == expected, "Checkout does not match requested CI head")
    bound = {
        "head": head,
        "source": verify.fingerprint(root),
        "run_id": os.environ.get("GITHUB_RUN_ID", "local"),
        "attempt": os.environ.get("GITHUB_RUN_ATTEMPT", "local"),
        "products_artifact_id": os.environ.get("SUWOP_SIMULATOR_ARTIFACT_ID", "local"),
        "environment": vrt.CONFIG,
        "profile_sha256": hashlib.sha256((root / "VRT/simslim.json").read_bytes()).hexdigest(),
        "comparator_sha256": hashlib.sha256(
            (root / "VRT/Tests/SnapshotComparison.swift").read_bytes()
        ).hexdigest(),
        "baselines": vrt.hashes(),
    }
    plan = requested_ui_plan()
    if plan is not None:
        bound["ui_plan"] = plan
    return bound


def durations():
    data = read(DURATIONS)
    require(data.get("schema_version") == 1, "Unknown UI duration schema")
    seconds = data["seconds"]
    require(
        seconds and all(isinstance(v, int) and v > 0 for v in seconds.values()),
        "Invalid UI durations",
    )
    return seconds


def audited_ui_workers(registered, scope, plan):
    require(
        isinstance(plan, dict)
        and set(plan) == {"sha256", "workers"}
        and plan["sha256"] == AUDITED_UI_PLAN_SHA256
        and type(plan["workers"]) is int
        and plan["workers"] in (1, 2),
        "Unknown audited VRT UI plan identity",
    )
    rows = read(AUDITED_UI_PLAN)
    canonical = json.dumps(rows, sort_keys=True, separators=(",", ":")) + "\n"
    require(
        hashlib.sha256(canonical.encode()).hexdigest() == AUDITED_UI_PLAN_SHA256,
        "Audited VRT UI manifest differs from the known plan",
    )
    listed = [row["id"] for row in rows]
    require(
        len(listed) == len(set(listed)) and sorted(listed) == registered["SuwopVRTUI"],
        "Audited VRT UI plan must match the complete UI inventory exactly",
    )
    secondary = set()
    for row in rows:
        _, group, method = row["id"].split("/")
        lane, worker = row["lane"], row["worker"]
        require(lane in range(1, UI_SHARDS + 1) and worker in (1, 2), "Invalid UI plan placement")
        if group in PINNED_UI_CLASSES:
            require((lane, worker) == (PINNED_UI_CLASSES[group] + 1, 1), "Wrong pinned UI owner")
        if worker == 2:
            secondary.add((group, method))
    require(
        secondary
        == {
            (group, method) for group, methods in INDEPENDENT_UI_CASES.items() for method in methods
        },
        "Audited VRT UI plan must use exactly the approved secondary cases",
    )
    lane = int(scope.removeprefix("ui-"))
    assigned = [
        sorted(row["id"] for row in rows if (row["lane"], row["worker"]) == (lane, worker))
        for worker in (1, 2)
    ]
    require(all(assigned), "Empty audited VRT UI worker")
    return assigned


def selection(registered, scope, plan=None):
    """Deterministic longest-first UI shards; the host lane selects its whole bundle."""
    require(scope in SCOPES, "Unknown lane")
    tests = registered[SCOPES[scope]]
    if scope == "host-snapshots":
        return tests
    if plan is not None:
        return sorted(
            test for worker in audited_ui_workers(registered, scope, plan) for test in worker
        )
    seconds = durations()
    # Unmeasured new tests count as a typical test until durations are refreshed.
    default = sorted(seconds.values())[len(seconds) // 2]
    loads = [0] * UI_SHARDS
    shards = [[] for _ in range(UI_SHARDS)]
    pinned = {
        test: PINNED_UI_CLASSES[test.split("/")[1]]
        for test in tests
        if test.split("/")[1] in PINNED_UI_CLASSES
    }
    for test, index in sorted(pinned.items()):
        loads[index] += seconds.get(test, default)
        shards[index].append(test)
    for test in sorted(
        (test for test in tests if test not in pinned),
        key=lambda test: (-seconds.get(test, default), test),
    ):
        index = min(range(UI_SHARDS), key=lambda index: (loads[index], index))
        loads[index] += seconds.get(test, default)
        shards[index].append(test)
    selected = sorted(shards[int(scope.removeprefix("ui-")) - 1])
    require(selected, "Empty UI shard")
    return selected


def host_worker_selection(registered):
    """Balance complete test classes without moving the screenshot cases between devices."""
    tests_by_class = {}
    for test in registered["SuwopVRT"]:
        tests_by_class.setdefault(test.split("/")[1], []).append(test)
    data = read(HOST_DURATIONS)
    require(data.get("schema_version") == 1, "Unknown host duration schema")
    measured = data["milliseconds"]
    require(
        measured and all(isinstance(v, int) and v > 0 for v in measured.values()),
        "Invalid host durations",
    )
    default = sorted(measured.values())[len(measured) // 2]
    weights = {name: measured.get(name, default) for name in tests_by_class}
    pinned = sorted(SNAPSHOT_CLASSES & tests_by_class.keys())
    assigned = [[test for name in pinned for test in tests_by_class[name]], []]
    load = [sum(weights[name] for name in pinned), 0]
    for name in sorted(
        tests_by_class.keys() - SNAPSHOT_CLASSES, key=lambda name: (-weights[name], name)
    ):
        worker = min(range(len(HOST_WORKERS)), key=lambda index: (load[index], index))
        assigned[worker].extend(tests_by_class[name])
        load[worker] += weights[name]
    require(all(assigned), "Empty host worker")
    return [sorted(tests) for tests in assigned]


def worker_names(scope):
    return HOST_WORKERS if scope == "host-snapshots" else UI_WORKERS


def worker_folders(artifacts):
    return sorted([*artifacts.glob("host-worker-*"), *artifacts.glob("ui-worker-*")])


def worker_selection(registered, scope, plan=None):
    if scope == "host-snapshots":
        return host_worker_selection(registered)
    require(plan is not None, "Two UI workers require the audited VRT UI plan")
    return audited_ui_workers(registered, scope, plan)


def only_testing(registered, scope, plan=None):
    if scope == "host-snapshots":
        return [SCOPES[scope]]
    return selection(registered, scope, plan)


def failed_result_identifiers(artifacts):
    result = artifacts / "Tests.xcresult"
    require(result.is_dir(), "Missing XCTest result bundle")
    raw = artifacts / "test-inventory.log"
    with raw.open("wb") as output, (artifacts / "test-inventory.stderr.log").open("wb") as errors:
        subprocess.run(  # noqa: S603 - pinned Xcode and fixed tool arguments
            [  # noqa: S607 - Xcode selected by vrt.sh
                "xcrun",
                "xcresulttool",
                "get",
                "test-results",
                "tests",
                "--path",
                str(result),
                "--compact",
            ],
            stdout=output,
            stderr=errors,
            check=True,
            timeout=15,
        )
    return failed_identifiers(read(raw))


def report_compare_failure(artifacts, scope):
    folders = worker_folders(artifacts) or [artifacts]
    failures = set()
    for folder in folders:
        if not (folder / "Tests.xcresult").is_dir():
            continue
        try:
            failures.update(failed_result_identifiers(folder))
        except (
            AttributeError,
            KeyError,
            OSError,
            TypeError,
            ValueError,
            subprocess.SubprocessError,
        ):
            if folder == artifacts:
                raise
            print(f"VRT: Failed XCTest identifiers unavailable for {folder.name}.", file=sys.stderr)
    identifiers = sorted(failures)
    require(identifiers, "No failed XCTest case identifiers")
    if scope:
        registered = lane_inventory(read(artifacts / "registered-tests.json"), scope)
        require(
            set(identifiers) <= set(selection(registered, scope, requested_ui_plan())),
            "Unexpected failed case in lane",
        )
    limit = 8
    print("VRT: Failed XCTest cases:")
    for identifier in identifiers[:limit]:
        print(identifier)
    if len(identifiers) > limit:
        print("VRT: Additional failed XCTest identifiers omitted.")


def validate_stages(values, *, final):
    names = [value[0] for value in values]
    expected = STAGES if final else STAGES - {"lane-validation"}
    require(len(names) == len(set(names)) and set(names) == expected, "Missing/duplicate stages")
    require(all(len(value) == 3 and value[2] == "0" for value in values), "A stage failed")
    return values


def stages(artifacts, *, final):
    values = [line.split("\t") for line in (artifacts / "stages.tsv").read_text().splitlines()]
    return validate_stages(values, final=final)


def worker_results(artifacts, scope, registered, plan=None):
    workers = worker_folders(artifacts)
    if scope != "host-snapshots":
        split = plan is not None and plan["workers"] == 2
        require(
            len(workers) == (2 if split else 0),
            "UI worker evidence does not match the audited plan mode",
        )
    if not workers:
        return executed_inventory(
            read(artifacts / "test-inventory.log"), read(artifacts / "test-summary.log"), vrt.CONFIG
        )
    host = scope == "host-snapshots"
    kind = "host" if host else "UI"
    bundle = SCOPES[scope]
    require(
        tuple(path.name for path in workers) == worker_names(scope),
        f"Missing or extra {kind} worker",
    )
    require(
        not any(
            any(worker.glob(pattern))
            for worker in workers
            for pattern in ("*-actual.png", "*-diff.png")
        ),
        "Snapshots must come from the primary simulator and be stored at the lane root",
    )
    devices = set()
    actual = []
    profiles = ("verify-profile.log", "second-profile.json")
    assignments = worker_selection(registered, scope, plan)
    for worker, profile_name, assigned in zip(workers, profiles, assignments, strict=True):
        expected = (worker / "only-testing.txt").read_text().splitlines()
        tests = read(worker / "test-inventory.log")
        summary = read(worker / "test-summary.log")
        executed = executed_inventory(tests, summary, vrt.CONFIG)
        require(
            expected == assigned and executed == {bundle: assigned},
            f"{kind} worker executed the wrong test IDs",
        )
        device = summary["devicesAndConfigurations"][0]["device"].get("deviceId")
        require(isinstance(device, str) and device, f"Missing {kind} worker simulator identity")
        profile = read(artifacts / profile_name)
        require(
            profile.get("ok") is True and profile.get("udid") == device,
            f"{worker.name} did not run on its verified simulator",
        )
        require(device not in devices, f"{kind} workers ran on the same simulator")
        devices.add(device)
        actual.extend(executed[bundle])
    require(
        sorted(actual) == selection(registered, scope, plan),
        f"{kind} workers did not execute the full lane",
    )
    return {bundle: sorted(actual)}


def validate_lane(artifacts, scope, before, after):
    require(scope in SCOPES, "Unknown lane")
    require(before == after, "Source/environment/baselines changed during lane")
    require(
        set(before["baselines"]) == {name + ".png" for name in vrt.SCREENS}, "Baseline set changed"
    )
    registered = lane_inventory(read(artifacts / "registered-tests.json"), scope)
    plan = before.get("ui_plan")
    actual = worker_results(artifacts, scope, registered, plan)
    require(
        actual == {SCOPES[scope]: selection(registered, scope, plan)},
        "Executed IDs differ from the complete lane selection",
    )
    captures = {p.name.removesuffix("-actual.png") for p in artifacts.glob("*-actual.png")}
    require(
        captures == (vrt.SCREENS if scope == "host-snapshots" else set()), "Wrong screen coverage"
    )
    require(not list(artifacts.glob("*-diff.png")), "Snapshot differences exist")
    return {"registered": registered, "executed": actual, "screens": sorted(captures)}


def validate_shutdown(artifacts):
    require((artifacts / "shutdown.log").exists(), "Missing owned shutdown evidence")
    if worker_folders(artifacts):
        require(
            (artifacts / "second-shutdown.log").exists(),
            "Missing second simulator shutdown evidence",
        )
        require(
            (artifacts / "second-delete.log").exists(), "Missing second simulator deletion evidence"
        )


def complete(root, artifacts, scope, status, passed):
    result = {
        "schema_version": 1,
        "scope": scope,
        "full_suite_passed": False,
        "record": False,
        "lane_passed": False,
    }
    try:
        require(status == "0" and passed == "1", "Lane did not finish successfully")
        before = read(artifacts / "before.json")
        result["identity"] = before
        result["evidence"] = validate_lane(artifacts, scope, before, identity(root))
        result["stages"] = stages(artifacts, final=True)
        # Shell includes owned-device shutdown in status before calling this function.
        validate_shutdown(artifacts)
        result["lane_passed"] = True
    except (ValueError, OSError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        result["error"] = str(error)
    write(artifacts / "lane-report.json", result)
    return 0 if result["lane_passed"] else 1


def resolve_inventory(path, kind):
    pages = read(path)
    items = [item for page in pages for item in page[kind]]
    require(
        pages
        and all(page["total_count"] == len(items) for page in pages)
        and len({item["id"] for item in items}) == len(items),
        f"Incomplete simulator {kind} inventory",
    )
    return items


def lane_sources(jobs, artifacts, head, run_id, attempt):
    if jobs is None:
        require(attempt == "1", "Re-run evidence requires the simulator job inventory")
        attempts = dict.fromkeys(SCOPES, attempt)
    else:
        attempts = latest_lane_attempts(jobs, run_id, attempt)
    return attempts, lane_artifact_ids(artifacts, head, run_id, attempts)


def latest_lane_attempts(jobs, run_id, attempt):
    attempts = {}
    for scope, job_name in LANE_JOB_NAMES.items():
        matches = [job for job in jobs if job["name"] == job_name and not carried_job(job)]
        require(matches, f"Missing simulator job for {job_name}")
        latest = max(job["run_attempt"] for job in matches)
        current = [job for job in matches if job["run_attempt"] == latest]
        require(len(current) == 1, f"Duplicate simulator job for {job_name} attempt {latest}")
        job = current[0]
        require(
            str(job["run_id"]) == run_id
            and 1 <= latest <= int(attempt)
            and job["status"] == "completed"
            and job["conclusion"] == "success",
            f"Latest simulator job for {job_name} attempt {latest} did not succeed",
        )
        attempts[scope] = str(latest)
    return attempts


def lane_artifact_ids(artifacts, head, run_id, attempts):
    artifact_ids = []
    for scope, attempt in attempts.items():
        suite = "vrt-ci-host" if scope == "host-snapshots" else f"vrt-ci-{scope}"
        name = f"{suite}-{head}-{run_id}-{attempt}"
        results = [artifact for artifact in artifacts if artifact["name"] == name]
        require(
            len(results) == 1 and results[0]["expired"] is False,
            f"Missing, duplicate or expired lane artifact: {name}. Re-run that simulator job.",
        )
        artifact_id = results[0]["id"]
        require(type(artifact_id) is int and artifact_id > 0, f"Invalid artifact ID for {name}")
        artifact_ids.append(str(artifact_id))
    require(len(set(artifact_ids)) == len(SCOPES), "Duplicate lane artifact IDs")
    return artifact_ids


def aggregate(reports, head, run_id, attempt, matrix_result, lane_attempts):
    require(matrix_result == "success", "Screenshot/UI/PhotoKit matrix did not succeed")
    require(len(reports) == len(SCOPES), "Missing/duplicate VRT lanes")
    require(set(lane_attempts) == set(SCOPES), "Missing/unknown simulator job attempts")
    by_scope = {}
    for report in reports:
        scope = report.get("scope")
        require(scope in SCOPES and scope not in by_scope, "Unknown/duplicate lane")
        require(
            report.get("schema_version") == 1
            and report.get("lane_passed") is True
            and report.get("full_suite_passed") is False
            and report.get("record") is False,
            "Not a successful explicitly partial lane",
        )
        validate_stages(report.get("stages", []), final=True)
        bound = report["identity"]
        require(
            (bound["head"], bound["run_id"], bound["attempt"])
            == (head, run_id, lane_attempts[scope]),
            "Stale head/run/attempt",
        )
        require(
            set(bound["baselines"]) == {name + ".png" for name in vrt.SCREENS},
            "Baseline set differs",
        )
        evidence = report["evidence"]
        registered = lane_inventory({"schema_version": 1, "bundles": evidence["registered"]}, scope)
        require(
            evidence["executed"]
            == {SCOPES[scope]: selection(registered, scope, bound.get("ui_plan"))},
            "Wrong lane IDs",
        )
        require(
            evidence["screens"] == sorted(vrt.SCREENS if scope == "host-snapshots" else []),
            "Wrong aggregate screenshot coverage",
        )
        by_scope[scope] = report
    host = by_scope["host-snapshots"]
    executed_ui = []
    for scope, report in by_scope.items():
        require(
            {**host["identity"], "attempt": attempt} == {**report["identity"], "attempt": attempt},
            "Lane source/environment/baseline identity differs",
        )
        require(
            all(
                host["evidence"]["registered"][bundle] == tests
                for bundle, tests in report["evidence"]["registered"].items()
            ),
            "Registered inventories differ from the complete host enumeration",
        )
        if scope != "host-snapshots":
            executed_ui += report["evidence"]["executed"]["SuwopVRTUI"]
    require(
        sorted(executed_ui) == host["evidence"]["registered"]["SuwopVRTUI"],
        "UI shards are not an exact partition of the registered UI bundle",
    )
    return {
        "schema_version": 1,
        "scope": "complete-ci-vrt",
        "passed": True,
        "record": False,
        "identity": {**host["identity"], "attempt": attempt},
        "lane_attempts": lane_attempts,
        "registered": host["evidence"]["registered"],
        "screens": host["evidence"]["screens"],
        "photokit": "Required separately by successful simulator matrix; native gate unchanged",
        "required_matrix_result": matrix_result,
    }


def main():
    operation, *args = sys.argv[1:]
    root = vrt.ROOT
    if operation == "begin":
        write(Path(args[0]) / "before.json", identity(root))
    elif operation == "ui-plan-check":
        requested_ui_plan()
    elif operation == "inventory":
        source, output, *requested_scope = args
        scope = requested_scope[0] if requested_scope else "host-snapshots"
        require(len(requested_scope) <= 1 and scope in SCOPES, "Unknown lane")
        bundles = BUNDLES if scope == "host-snapshots" else UI_BUNDLES
        write(
            Path(output),
            {
                "schema_version": 1,
                "bundles": enumerate_inventory(read(Path(source)), bundles=bundles),
            },
        )
    elif operation == "durations":
        # Refresh shard balance from completed lanes' compare.log files.
        seconds = {}
        for log in args:
            for match in re.finditer(
                r"Test Case '-\[SuwopVRTUI\.(\w+) (\w+)\]' passed \(([0-9.]+) seconds\)",
                Path(log).read_text(),
            ):
                seconds[f"SuwopVRTUI/{match[1]}/{match[2]}"] = max(1, round(float(match[3])))
        require(seconds, "No passed UI test durations")
        write(DURATIONS, {"schema_version": 1, "seconds": dict(sorted(seconds.items()))})
    elif operation == "select":
        artifacts, scope = Path(args[0]), args[1]
        registered = lane_inventory(read(artifacts / "registered-tests.json"), scope)
        (artifacts / "only-testing.txt").write_text(
            "".join(f"{item}\n" for item in only_testing(registered, scope, requested_ui_plan()))
        )
    elif operation == "select-workers":
        artifacts, scope = Path(args[0]), args[1]
        registered = lane_inventory(read(artifacts / "registered-tests.json"), scope)
        for name, selected in zip(
            worker_names(scope),
            worker_selection(registered, scope, requested_ui_plan()),
            strict=True,
        ):
            worker = artifacts / name
            worker.mkdir()
            (worker / "only-testing.txt").write_text("".join(f"{test}\n" for test in selected))
    elif operation == "compare-failure":
        report_compare_failure(Path(args[0]), args[1])
    elif operation == "validate":
        artifacts, scope = Path(args[0]), args[1]
        stages(artifacts, final=False)
        write(
            artifacts / "validation.json",
            validate_lane(artifacts, scope, read(artifacts / "before.json"), identity(root)),
        )
    elif operation == "report":
        return complete(root, Path(args[0]), *args[1:])
    elif operation == "resolve":
        require(
            os.environ["SIMULATOR_RESULT"] == "success",
            "Screenshot/UI/PhotoKit matrix did not succeed",
        )
        artifacts, output, *job_files = map(Path, args)
        jobs = None
        if job_files:
            (jobs_file,) = job_files
            jobs = resolve_inventory(jobs_file, "jobs")
        attempts, artifact_ids = lane_sources(
            jobs,
            resolve_inventory(artifacts, "artifacts"),
            os.environ["GITHUB_SHA"],
            os.environ["GITHUB_RUN_ID"],
            os.environ["GITHUB_RUN_ATTEMPT"],
        )
        write(output, attempts)
        print(",".join(artifact_ids))
    elif operation == "aggregate":
        directory, head, run_id, attempt, matrix_result, attempts_file = args
        (Path(directory) / "aggregate.json").unlink(missing_ok=True)
        attempts = read(Path(attempts_file))
        expected = identity(root)
        require(
            expected["products_artifact_id"].isdigit(), "Missing simulator producer artifact ID"
        )
        reports = []
        for path in Path(directory).rglob("lane-report.json"):
            report = read(path)
            artifacts = path.parent
            require(
                report.get("identity") == {**expected, "attempt": attempts[report["scope"]]},
                "Artifact differs from aggregate checkout or producer",
            )
            evidence = validate_lane(
                artifacts, report["scope"], read(artifacts / "before.json"), report["identity"]
            )
            require(evidence == report.get("evidence"), "Report differs from raw completed result")
            require(stages(artifacts, final=True) == report.get("stages"), "Reported stages differ")
            validate_shutdown(artifacts)
            reports.append(report)
        write(
            Path(directory) / "aggregate.json",
            aggregate(reports, head, run_id, attempt, matrix_result, attempts),
        )
    else:
        raise ValueError("Unknown VRT lane operation")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
