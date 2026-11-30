"""Source-bound partial VRT lane reports; only their exact union is complete CI VRT."""

import hashlib
import json
import os
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path

import verify
import vrt
from vrt_test_inventory import (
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
WORKER_NAMES = ("worker-1", "worker-2")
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


def selection(registered, scope):
    """Deterministic longest-first UI shards; the host lane selects its whole bundle."""
    require(scope in SCOPES, "Unknown lane")
    tests = registered[SCOPES[scope]]
    if scope == "host-snapshots":
        return tests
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


def only_testing(registered, scope):
    if scope == "host-snapshots":
        return [SCOPES[scope]]
    return selection(registered, scope)


def ui_workers(registered, scope):
    require(scope in SCOPES and SCOPES[scope] == "SuwopVRTUI", "Two simulators require a UI lane")
    seconds = durations()
    default = sorted(seconds.values())[len(seconds) // 2]
    by_class = {}
    for identifier in selection(registered, scope):
        by_class.setdefault(identifier.split("/")[1], []).append(identifier)
    require(len(by_class) >= 2, "The lane has fewer than two UI test classes")
    groups = [[], []]
    loads = [0, 0]
    for cases in sorted(
        by_class.values(),
        key=lambda values: (-sum(seconds.get(v, default) for v in values), values),
    ):
        index = min(range(2), key=loads.__getitem__)
        groups[index].extend(cases)
        loads[index] += sum(seconds.get(value, default) for value in cases)
    return [sorted(group) for group in groups]


def worker_directories(artifacts):
    return [artifacts / "workers" / name for name in WORKER_NAMES]


def result_file(artifacts, kind):
    require(kind in {"tests", "summary"}, "Unknown XCTest result type")
    return artifacts / ("test-inventory.log" if kind == "tests" else "test-summary.log")


def export_result(artifacts, kind, timeout):
    result = artifacts / "Tests.xcresult"
    require(result.is_dir(), "Missing XCTest result bundle")
    raw = result_file(artifacts, kind)
    with raw.open("wb") as output, raw.with_suffix(".stderr.log").open("wb") as errors:
        subprocess.run(  # noqa: S603 - pinned Xcode and fixed tool arguments
            [  # noqa: S607 - Xcode selected by vrt.sh
                "xcrun",
                "xcresulttool",
                "get",
                "test-results",
                kind,
                "--path",
                str(result),
                "--compact",
            ],
            stdout=output,
            stderr=errors,
            check=True,
            timeout=timeout,
        )
    return raw


def report_compare_failure(artifacts, scope):
    parallel = (artifacts / "workers").exists()
    roots = worker_directories(artifacts) if parallel else [artifacts]
    if scope:
        registered = registered_inventory(read(artifacts / "registered-tests.json"))
        assignments = ui_workers(registered, scope) if parallel else [selection(registered, scope)]
    else:
        assignments = [None] * len(roots)
    identifiers = set()
    errors = []
    for root, assigned in zip(roots, assignments, strict=True):
        try:
            failed = failed_identifiers(read(export_result(root, "tests", 15)))
            if assigned is not None:
                require(set(failed) <= set(assigned), "Unexpected failed case for this selection")
            identifiers.update(failed)
        except (ValueError, OSError, KeyError, TypeError, subprocess.SubprocessError) as error:
            errors.append((root.name, error))
    if not identifiers and errors:
        raise errors[0][1]
    require(identifiers, "No failed XCTest case identifiers")
    limit = 8
    print("VRT: Failed XCTest cases:")
    for identifier in sorted(identifiers)[:limit]:
        print(identifier)
    if len(identifiers) > limit:
        print("VRT: Additional failed XCTest identifiers omitted.")
    for worker, error in errors:
        print(f"VRT: Failed XCTest evidence unavailable for {worker}.")
        print(f"{worker}: {error}", file=sys.stderr)


def logged_durations(logs):
    seconds = {}
    for path in logs:
        path = Path(path)
        sources = [path]
        if path.name == "compare.log" and (path.parent / "workers").is_dir():
            require(
                read(path.parent / "lane-report.json").get("lane_passed") is True,
                "Parallel duration refresh requires a passing lane",
            )
            sources = [
                directory / "xcodebuild.log" for directory in worker_directories(path.parent)
            ]
        for source in sources:
            for match in re.finditer(
                r"Test Case '-\[SuwopVRTUI\.(\w+) (\w+)\]' passed \(([0-9.]+) seconds\)",
                source.read_text(),
            ):
                seconds[f"SuwopVRTUI/{match[1]}/{match[2]}"] = max(1, round(float(match[3])))
    require(seconds, "No passed UI test durations")
    return dict(sorted(seconds.items()))


def validate_stages(values, *, final):
    names = [value[0] for value in values]
    expected = STAGES if final else STAGES - {"lane-validation"}
    require(len(names) == len(set(names)) and set(names) == expected, "Missing/duplicate stages")
    require(all(len(value) == 3 and value[2] == "0" for value in values), "A stage failed")
    return values


def stages(artifacts, *, final):
    values = [line.split("\t") for line in (artifacts / "stages.tsv").read_text().splitlines()]
    return validate_stages(values, final=final)


def executed_ui_workers(artifacts, registered, scope):
    roots = worker_directories(artifacts)
    require(
        {path.name for path in (artifacts / "workers").iterdir()} == set(WORKER_NAMES),
        "Missing or unexpected UI workers",
    )
    executed, devices = [], set()
    for root, group in zip(roots, ui_workers(registered, scope), strict=True):
        tests = read(result_file(root, "tests"))
        actual = executed_inventory(tests, read(result_file(root, "summary")), vrt.CONFIG)
        require(actual == {"SuwopVRTUI": group}, "Executed IDs differ from the UI worker selection")
        device = tests["devices"][0]["deviceId"]
        require(
            isinstance(device, str)
            and re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", device, re.IGNORECASE),
            "Invalid UI worker simulator identifier",
        )
        profile = read(root / "verify-profile.log")
        profile_device = profile.get("udid")
        require(
            profile.get("ok") is True
            and isinstance(profile_device, str)
            and profile_device.lower() == device.lower(),
            "Wrong UI worker simulator profile",
        )
        devices.add(device.lower())
        executed.extend(group)
    require(len(devices) == len(roots), "UI workers did not use distinct simulators")
    return {"SuwopVRTUI": sorted(executed)}


def validate_lane(artifacts, scope, before, after):
    require(scope in SCOPES, "Unknown lane")
    require(before == after, "Source/environment/baselines changed during lane")
    require(
        set(before["baselines"]) == {name + ".png" for name in vrt.SCREENS}, "Baseline set changed"
    )
    registered = registered_inventory(read(artifacts / "registered-tests.json"))
    simulator_count = 1
    if (artifacts / "workers").exists():
        actual = executed_ui_workers(artifacts, registered, scope)
        simulator_count = len(WORKER_NAMES)
        require(
            not list((artifacts / "workers").rglob("*-actual.png")),
            "Unexpected UI worker screen captures",
        )
        require(
            not list((artifacts / "workers").rglob("*-diff.png")),
            "Unexpected UI worker screen differences",
        )
    else:
        actual = executed_inventory(
            read(result_file(artifacts, "tests")),
            read(result_file(artifacts, "summary")),
            vrt.CONFIG,
        )
    require(
        actual == {SCOPES[scope]: selection(registered, scope)},
        "Executed IDs differ from the complete lane selection",
    )
    captures = {p.name.removesuffix("-actual.png") for p in artifacts.glob("*-actual.png")}
    require(
        captures == (vrt.SCREENS if scope == "host-snapshots" else set()), "Wrong screen coverage"
    )
    require(not list(artifacts.glob("*-diff.png")), "Snapshot differences exist")
    return {
        "registered": registered,
        "executed": actual,
        "screens": sorted(captures),
        "simulator_count": simulator_count,
    }


def validate_shutdown(artifacts):
    require((artifacts / "shutdown.log").is_file(), "Missing owned shutdown evidence")
    if (artifacts / "workers").exists():
        require(
            (artifacts / "worker-2-shutdown.log").is_file(),
            "Missing second simulator shutdown evidence",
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


def carried_job(job):
    """GitHub can copy old executions into a new attempt with a new job ID."""
    if job["status"] != "completed" or not job["started_at"] or not job["completed_at"]:
        return False
    created, started, finished = (
        datetime.fromisoformat(job[field]) for field in ("created_at", "started_at", "completed_at")
    )
    return started < created and finished <= created


def lane_sources(jobs, artifacts, head, run_id, attempt):
    """Select evidence using GitHub job attempts before looking at any artifacts."""
    attempts = {}
    artifact_ids = []
    for scope, job_name in LANE_JOB_NAMES.items():
        suite = "vrt-ci-host" if scope == "host-snapshots" else f"vrt-ci-{scope}"
        matches = [job for job in jobs if job["name"] == job_name and not carried_job(job)]
        require(matches, f"Missing simulator job for {suite}")
        latest = max(job["run_attempt"] for job in matches)
        current = [job for job in matches if job["run_attempt"] == latest]
        require(len(current) == 1, f"Duplicate simulator job for {suite} attempt {latest}")
        job = current[0]
        require(
            str(job["run_id"]) == run_id
            and 1 <= latest <= int(attempt)
            and job["status"] == "completed"
            and job["conclusion"] == "success",
            f"Latest simulator job for {suite} attempt {latest} did not succeed",
        )
        name = f"{suite}-{head}-{run_id}-{latest}"
        results = [artifact for artifact in artifacts if artifact["name"] == name]
        require(
            len(results) == 1 and results[0]["expired"] is False,
            f"Missing, duplicate or expired lane artifact: {name}. Re-run that simulator job.",
        )
        artifact_id = results[0]["id"]
        require(type(artifact_id) is int and artifact_id > 0, f"Invalid artifact ID for {name}")
        artifact_ids.append(str(artifact_id))
        attempts[scope] = str(latest)
    require(len(set(artifact_ids)) == len(SCOPES), "Duplicate lane artifact IDs")
    return attempts, artifact_ids


def aggregate(reports, head, run_id, attempt, matrix_result, lane_attempts, expected_ui_workers):
    require(matrix_result == "success", "Screenshot/UI/PhotoKit matrix did not succeed")
    require(expected_ui_workers in (1, 2), "Invalid workflow UI simulator count")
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
        expected_count = 1 if scope == "host-snapshots" else expected_ui_workers
        count = evidence.get("simulator_count")
        require(
            type(count) is int and count == expected_count,
            f"{scope} used {count} simulator(s); workflow requires {expected_count}",
        )
        registered = registered_inventory({"schema_version": 1, "bundles": evidence["registered"]})
        require(
            evidence["executed"] == {SCOPES[scope]: selection(registered, scope)}, "Wrong lane IDs"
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
            host["evidence"]["registered"] == report["evidence"]["registered"],
            "Full registered inventories differ",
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
        "lane_simulator_counts": {
            scope: report["evidence"]["simulator_count"] for scope, report in by_scope.items()
        },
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
        write(
            Path(args[1]),
            {"schema_version": 1, "bundles": enumerate_inventory(read(Path(args[0])))},
        )
    elif operation == "durations":
        write(DURATIONS, {"schema_version": 1, "seconds": logged_durations(args)})
    elif operation == "select":
        artifacts, scope = Path(args[0]), args[1]
        registered = registered_inventory(read(artifacts / "registered-tests.json"))
        (artifacts / "only-testing.txt").write_text(
            "".join(f"{item}\n" for item in only_testing(registered, scope))
        )
    elif operation == "compare-failure":
        report_compare_failure(Path(args[0]), args[1])
    elif operation == "export-workers":
        artifacts, kind = args
        for directory in worker_directories(Path(artifacts)):
            export_result(directory, kind, timeout=120)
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
        jobs, artifacts, output = map(Path, args)
        attempts, artifact_ids = lane_sources(
            [job for page in read(jobs) for job in page["jobs"]],
            [artifact for page in read(artifacts) for artifact in page["artifacts"]],
            os.environ["GITHUB_SHA"],
            os.environ["GITHUB_RUN_ID"],
            os.environ["GITHUB_RUN_ATTEMPT"],
        )
        write(output, attempts)
        print(",".join(artifact_ids))
    elif operation == "aggregate":
        directory, head, run_id, attempt, matrix_result, attempts_file, expected_count = args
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
            aggregate(reports, head, run_id, attempt, matrix_result, attempts, int(expected_count)),
        )
    else:
        raise ValueError("Unknown VRT lane operation")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
