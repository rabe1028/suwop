"""Source-bound partial VRT lane reports; only their exact union is complete CI VRT."""

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

from scripts.lib import verify
from scripts.lib.actions_jobs import carried_job
from scripts.vrt import vrt
from scripts.vrt.vrt_test_inventory import (
    BUNDLES,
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
FLOW_REVIEW_UI_CLASS = "SuwopVRTUI/FlowReviewRunner"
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
SNAPSHOT_CLASSES = {
    "VisualRegressionTests",
    "ImmichArchiveScreensTests",
    "ImmichVisibilityScreensTests",
}
HOST_WORKERS = ("host-worker-1", "host-worker-2")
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
UI_STAGES = STAGES - {"enumerate", "inventory"}


def read(path):
    return json.loads(path.read_text())


def write(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def identity(root):
    head = verify.capture(["git", "rev-parse", "HEAD"], root)
    expected = os.environ.get("GITHUB_SHA", head)
    require(head == expected, "Checkout does not match requested CI head")
    return {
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


def durations():
    data = read(DURATIONS)
    require(data.get("schema_version") == 1, "Unknown UI duration schema")
    seconds = data["seconds"]
    require(
        seconds and all(isinstance(v, int) and v > 0 for v in seconds.values()),
        "Invalid UI durations",
    )
    return seconds


def ui_index(scope):
    require(scope in SCOPES and scope != "host-snapshots", "Unknown UI lane")
    return int(scope.removeprefix("ui-")) - 1


def ui_class(test):
    return "/".join(test.split("/")[:2])


def ui_plans():
    """Longest-first UI shards from committed durations alone; the last shard owns the rest."""
    seconds = {
        test: time for test, time in durations().items() if ui_class(test) != FLOW_REVIEW_UI_CLASS
    }
    last = UI_SHARDS - 1
    require(
        all(index < last for index in PINNED_UI_CLASSES.values()),
        "Pinned UI class on the remainder shard",
    )
    loads = [0] * UI_SHARDS
    only = [set() for _ in range(UI_SHARDS)]
    for test in sorted(seconds):
        name = test.split("/")[1]
        if name in PINNED_UI_CLASSES:
            index = PINNED_UI_CLASSES[name]
            loads[index] += seconds[test]
            only[index].add(ui_class(test))
    unpinned = (test for test in seconds if test.split("/")[1] not in PINNED_UI_CLASSES)
    for test in sorted(unpinned, key=lambda test: (-seconds[test], test)):
        index = min(range(UI_SHARDS), key=lambda index: (loads[index], index))
        loads[index] += seconds[test]
        only[index].add(test)
    require(all(only[:last]), "Empty UI shard")
    earlier = sorted(set().union(*only[:last]))
    return [
        *({"only": sorted(group), "skip": []} for group in only[:last]),
        {"only": [SCOPES["ui-1"]], "skip": sorted([*earlier, FLOW_REVIEW_UI_CLASS])},
    ]


def ui_owner(test, plans):
    if ui_class(test) == FLOW_REVIEW_UI_CLASS:
        return None
    for index, plan in enumerate(plans[:-1]):
        if test in plan["only"] or ui_class(test) in plan["only"]:
            return index
    return len(plans) - 1


def ui_selection(tests, scope, plans=None):
    index = ui_index(scope)
    plans = plans or ui_plans()
    return sorted(test for test in tests if ui_owner(test, plans) == index)


def lane_plan(scope):
    if scope == "host-snapshots":
        return {"only": [SCOPES[scope]], "skip": []}
    return ui_plans()[ui_index(scope)]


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
    folders = sorted(artifacts.glob("host-worker-*")) or [artifacts]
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
    if scope == "host-snapshots":
        registered = registered_inventory(read(artifacts / "registered-tests.json"))
        require(set(identifiers) <= set(registered["SuwopVRT"]), "Unexpected failed case in lane")
    elif scope:
        plans = ui_plans()
        index = ui_index(scope)
        require(
            all(ui_owner(test, plans) == index for test in identifiers),
            "Unexpected failed case in lane",
        )
    limit = 8
    print("VRT: Failed XCTest cases:")
    for identifier in identifiers[:limit]:
        print(identifier)
    if len(identifiers) > limit:
        print("VRT: Additional failed XCTest identifiers omitted.")


def validate_stages(values, scope, *, final):
    names = [value[0] for value in values]
    require(scope in SCOPES, "Unknown lane")
    stage_set = STAGES if scope == "host-snapshots" else UI_STAGES
    expected = stage_set if final else stage_set - {"lane-validation"}
    require(len(names) == len(set(names)) and set(names) == expected, "Missing/duplicate stages")
    require(all(len(value) == 3 and value[2] == "0" for value in values), "A stage failed")
    return values


def stages(artifacts, scope, *, final):
    values = [line.split("\t") for line in (artifacts / "stages.tsv").read_text().splitlines()]
    return validate_stages(values, scope, final=final)


def host_worker_results(artifacts, scope, registered):
    workers = sorted(artifacts.glob("host-worker-*"))
    if not workers:
        return executed_inventory(
            read(artifacts / "test-inventory.log"), read(artifacts / "test-summary.log"), vrt.CONFIG
        )
    require(scope == "host-snapshots", "Only the host VRT lane may run split results")
    require(tuple(path.name for path in workers) == HOST_WORKERS, "Missing or extra host worker")
    require(
        not any(workers[1].glob("*-actual.png")) and not any(workers[1].glob("*-diff.png")),
        "Snapshots must come from the primary simulator",
    )
    devices = set()
    classes = set()
    actual = []
    profiles = ("verify-profile.log", "second-profile.json")
    for worker, profile_name in zip(workers, profiles, strict=True):
        expected = (worker / "only-testing.txt").read_text().splitlines()
        require(expected == sorted(set(expected)) and expected, "Invalid host worker selection")
        tests = read(worker / "test-inventory.log")
        summary = read(worker / "test-summary.log")
        executed = executed_inventory(tests, summary, vrt.CONFIG)
        require(executed == {"SuwopVRT": expected}, "Host worker executed the wrong test IDs")
        selected_classes = {test.split("/")[1] for test in expected}
        require(not selected_classes & classes, "A host test class was split across devices")
        if worker != workers[0]:
            require(not selected_classes & SNAPSHOT_CLASSES, "Snapshots ran on multiple devices")
        classes.update(selected_classes)
        device = summary["devicesAndConfigurations"][0]["device"].get("deviceId")
        require(isinstance(device, str) and device, "Missing host worker simulator identity")
        profile = read(artifacts / profile_name)
        require(
            profile.get("ok") is True and profile.get("udid") == device,
            f"{worker.name} did not run on its verified simulator",
        )
        require(device not in devices, "Host workers ran on the same simulator")
        devices.add(device)
        actual.extend(executed["SuwopVRT"])
    require(
        sorted(actual) == registered["SuwopVRT"], "Host workers did not execute the full bundle"
    )
    return {"SuwopVRT": sorted(actual)}


def validate_lane(artifacts, scope, before, after):
    require(scope in SCOPES, "Unknown lane")
    require(before == after, "Source/environment/baselines changed during lane")
    require(
        set(before["baselines"]) == {name + ".png" for name in vrt.SCREENS}, "Baseline set changed"
    )
    if scope == "host-snapshots":
        registered = registered_inventory(read(artifacts / "registered-tests.json"))
        actual = host_worker_results(artifacts, scope, registered)
        require(
            actual == {"SuwopVRT": registered["SuwopVRT"]},
            "Executed IDs differ from the complete lane selection",
        )
        evidence = {"registered": registered, "executed": actual}
    else:
        plans = ui_plans()
        plan = plans[ui_index(scope)]
        for name, key in (("only-testing.txt", "only"), ("skip-testing.txt", "skip")):
            require(
                (artifacts / name).read_text() == "".join(f"{item}\n" for item in plan[key]),
                "Lane selection files differ from the UI plan",
            )
        actual = executed_inventory(
            read(artifacts / "test-inventory.log"), read(artifacts / "test-summary.log"), vrt.CONFIG
        )
        require(
            set(actual) == {"SuwopVRTUI"}
            and actual["SuwopVRTUI"]
            and all(ui_owner(test, plans) == ui_index(scope) for test in actual["SuwopVRTUI"]),
            "Executed IDs differ from the complete lane selection",
        )
        evidence = {"plan": plan, "executed": actual}
    captures = {p.name.removesuffix("-actual.png") for p in artifacts.glob("*-actual.png")}
    require(
        captures == (vrt.SCREENS if scope == "host-snapshots" else set()), "Wrong screen coverage"
    )
    require(not list(artifacts.glob("*-diff.png")), "Snapshot differences exist")
    return {**evidence, "screens": sorted(captures)}


def validate_shutdown(artifacts):
    require((artifacts / "shutdown.log").exists(), "Missing owned shutdown evidence")
    if any(artifacts.glob("host-worker-*")):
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
        result["stages"] = stages(artifacts, scope, final=True)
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
        validate_stages(report.get("stages", []), scope, final=True)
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
        if scope == "host-snapshots":
            registered = registered_inventory(
                {"schema_version": 1, "bundles": evidence["registered"]}
            )
            require(evidence["executed"] == {"SuwopVRT": registered["SuwopVRT"]}, "Wrong lane IDs")
        else:
            require(evidence["plan"] == ui_plans()[ui_index(scope)], "UI plan differs")
        require(
            evidence["screens"] == sorted(vrt.SCREENS if scope == "host-snapshots" else []),
            "Wrong aggregate screenshot coverage",
        )
        by_scope[scope] = report
    host = by_scope["host-snapshots"]
    host_registered = registered_inventory(
        {"schema_version": 1, "bundles": host["evidence"]["registered"]}
    )
    executed_ui = []
    for scope, report in by_scope.items():
        require(
            {**host["identity"], "attempt": attempt} == {**report["identity"], "attempt": attempt},
            "Lane source/environment/baseline identity differs",
        )
        if scope != "host-snapshots":
            require(
                report["evidence"]["executed"]
                == {"SuwopVRTUI": ui_selection(host_registered["SuwopVRTUI"], scope)},
                "Wrong lane IDs",
            )
            executed_ui += report["evidence"]["executed"]["SuwopVRTUI"]
    require(
        sorted(executed_ui)
        == [
            test for test in host_registered["SuwopVRTUI"] if ui_class(test) != FLOW_REVIEW_UI_CLASS
        ],
        "UI shards are not an exact partition of the sharded UI tests",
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
    elif operation == "inventory":
        source, output = args
        write(
            Path(output),
            {
                "schema_version": 1,
                "bundles": enumerate_inventory(read(Path(source)), bundles=BUNDLES),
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
        require(scope in SCOPES, "Unknown lane")
        plan = lane_plan(scope)
        for name, key in (("only-testing.txt", "only"), ("skip-testing.txt", "skip")):
            (artifacts / name).write_text("".join(f"{item}\n" for item in plan[key]))
    elif operation == "select-host-workers":
        artifacts = Path(args[0])
        registered = registered_inventory(read(artifacts / "registered-tests.json"))
        for name, selected in zip(HOST_WORKERS, host_worker_selection(registered), strict=True):
            worker = artifacts / name
            worker.mkdir()
            (worker / "only-testing.txt").write_text("".join(f"{test}\n" for test in selected))
    elif operation == "compare-failure":
        report_compare_failure(Path(args[0]), args[1])
    elif operation == "validate":
        artifacts, scope = Path(args[0]), args[1]
        stages(artifacts, scope, final=False)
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
            require(
                stages(artifacts, report["scope"], final=True) == report.get("stages"),
                "Reported stages differ",
            )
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
