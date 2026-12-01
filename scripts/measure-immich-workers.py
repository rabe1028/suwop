"""Measure identical Immich 3.3.3 cases on one and two isolated Compose projects."""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Event
from uuid import uuid4

from verify import fingerprint

RELEASE = {"major": 3, "minor": 3, "patch": 3, "prerelease": None}


class MeasurementError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def capture(*command):
    # All callers use pinned tools with literal commands or benchmark-owned identifiers.
    return subprocess.check_output(command, text=True).strip()  # noqa: S603


def require(condition, message, code="benchmark-invariant"):
    if not condition:
        raise MeasurementError(code, message)


def read_json(path):
    return json.loads(path.read_text())


def build_test_binary(output):
    cargo = shutil.which("cargo")
    require(cargo is not None, "cargo is unavailable")
    cargo_messages = output / "cargo.jsonl"
    with cargo_messages.open("wb") as messages, (output / "cargo.log").open("wb") as log:
        subprocess.run(  # noqa: S603
            [
                cargo,
                "test",
                "--locked",
                "-p",
                "suwop-core",
                "--test",
                "immich_live",
                "--no-run",
                "--message-format=json",
            ],
            stdout=messages,
            stderr=log,
            check=True,
        )
    messages = (json.loads(line) for line in cargo_messages.read_text().splitlines())
    candidates = [
        Path(message["executable"])
        for message in messages
        if message["reason"] == "compiler-artifact"
        and message["target"]["name"] == "immich_live"
        and message["target"]["kind"] == ["test"]
        and message.get("executable")
    ]
    require(len(candidates) == 1 and candidates[0].is_file(), "Expected one Immich test binary")
    return candidates[0].resolve()


def file_digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def inventory(path):
    names = [
        line.removesuffix(": test")
        for line in path.read_text().splitlines()
        if line.endswith(": test")
    ]
    require(len(names) == len(set(names)), f"Duplicate tests in {path.name}", "duplicate-test")
    return set(names)


def owned_resources(project):
    label = f"label=com.docker.compose.project={project}"
    commands = (("ps", "-aq"), ("volume", "ls", "-q"), ("network", "ls", "-q"))
    return [capture("docker", *command, "--filter", label) for command in commands]


def run_worker(project, cases, all_cases, binary, work):
    require(
        not any(owned_resources(project)), f"Compose project already exists: {project}", "project"
    )
    work.mkdir()
    exclusions = work / "exclude.txt"
    exclusions.write_text("".join(f"{name}\n" for name in sorted(all_cases - cases)))
    evidence = work / "evidence"
    env = dict(
        os.environ,
        IMMICH_VERSION="v3.3.3",
        IMMICH_TEST_PROJECT=project,
        IMMICH_TEST_PORT="0",
        KEEP_IMMICH_TEST_ENV="0",
        SUWOP_NATIVE_LIVE_EVIDENCE_DIR=str(evidence),
        SUWOP_IMMICH_MEASUREMENT_BINARY=str(binary),
        SUWOP_IMMICH_MEASUREMENT_EXCLUSIONS=str(exclusions),
    )
    log = work / "integration.log"
    bash = shutil.which("bash")
    require(bash is not None, "bash is unavailable")
    start = time.monotonic()
    with log.open("wb") as stream:
        completed = subprocess.run(  # noqa: S603
            [bash, "scripts/immich-integration-test.sh", "--measure"],
            env=env,
            stdout=stream,
            stderr=subprocess.STDOUT,
            check=False,
        )
    seconds = time.monotonic() - start
    require(not any(owned_resources(project)), f"Compose resources remain: {project}", "cleanup")
    output = log.read_text()
    results = re.findall(r"^test (\w+(?:::\w+)*) \.\.\. (ok|FAILED|ignored)$", output, re.MULTILINE)
    if completed.returncode:
        print(f"{project} exited {completed.returncode}. Completed cases: {results}", flush=True)
        raise MeasurementError("integration-exit", f"Integration failed: {project}")
    require(
        len(results) == len(cases) and set(results) == {(case, "ok") for case in cases},
        f"Unexpected executed tests in {project}: {results}",
        "executed-tests",
    )
    summary = re.search(
        rf"^test result: ok\. {len(cases)} passed; 0 failed; 0 ignored;.* finished in ([\d.]+)s$",
        output,
        re.MULTILINE,
    )
    require(summary is not None, f"Missing passing result summary: {project}", "test-summary")
    require(
        inventory(evidence / "applicable-tests.txt") == all_cases,
        "Release inventory drifted",
        "release-inventory",
    )
    require(
        inventory(evidence / "worker-tests.txt") == cases,
        "Worker inventory drifted",
        "worker-inventory",
    )
    version = read_json(evidence / "server-version.json")
    require(version == RELEASE, f"Wrong server release: {version}", "server-release")
    endpoint = (evidence / "measurement-url.txt").read_text().strip()
    require(
        re.fullmatch(r"http://127\.0\.0\.1:[1-9]\d*", endpoint),
        "Invalid loopback endpoint",
        "endpoint",
    )
    return {
        "project": project,
        "port": int(endpoint.rsplit(":", 1)[1]),
        "seconds": round(seconds, 2),
        "test_seconds": float(summary[1]),
        "image": read_json(evidence / "image-identity.json"),
        "executed": sorted(cases),
    }


def minimum_available_memory(stop):
    meminfo = Path("/proc/meminfo")
    if not meminfo.is_file():
        return None
    minimum = None
    while True:
        available = int(
            re.search(r"^MemAvailable:\s+(\d+) kB", meminfo.read_text(), re.MULTILINE)[1]
        )
        minimum = available if minimum is None else min(minimum, available)
        if stop.wait(1):
            return minimum


def measure(label, groups, all_cases, binary, work):
    work.mkdir()
    stop = Event()
    start = time.monotonic()
    results = []
    failures = []
    with ThreadPoolExecutor(max_workers=len(groups) + 1) as pool:
        memory = pool.submit(minimum_available_memory, stop)
        try:
            workers = [
                pool.submit(
                    run_worker,
                    f"suwop-measure-{uuid4().hex[:10]}",
                    cases,
                    all_cases,
                    binary,
                    work / f"worker-{index}",
                )
                for index, cases in enumerate(groups, 1)
            ]
            for index, worker in enumerate(workers, 1):
                try:
                    results.append(worker.result())
                except Exception as error:
                    failure = {"worker": index, "error_type": type(error).__name__}
                    if isinstance(error, MeasurementError):
                        failure["reason"] = error.code
                    failures.append(failure)
            wall = round(time.monotonic() - start, 2)
        finally:
            stop.set()
    if len({result["port"] for result in results}) != len(results):
        failures.append({"error_type": "WorkerEndpointOverlap"})
    print(f"{label}: {wall}s, {len(results)}/{len(groups)} Compose projects passed", flush=True)
    return {
        "label": label,
        "passed": not failures,
        "seconds": wall,
        "min_available_kib": memory.result(),
        "workers": results,
        "failures": failures,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--one-pair", action="store_true")
    args = parser.parse_args()
    output = args.output.resolve()
    root = Path(capture("git", "rev-parse", "--show-toplevel")).resolve()
    require(Path.cwd() == root, "Run from the workspace root")
    require(not output.is_relative_to(root), "Keep measurement output outside the source checkout")
    output.mkdir()
    source = fingerprint(root)
    head = capture("git", "rev-parse", "HEAD")
    manifest = read_json(Path(__file__).with_name("immich-worker-cases.json"))
    groups = [set(group) for group in manifest]
    all_cases = set().union(*groups)
    require(
        len(groups) == 2 and all(groups) and sum(map(len, manifest)) == len(all_cases) == 18,
        "Shards must partition the 18 supported cases exactly once",
    )
    report = {
        "head": head,
        "source": source,
        "stage": "build-binary",
        "arms": [],
        "verified": False,
    }
    path = output / "timings.json"
    path.write_text(json.dumps(report, indent=2) + "\n")
    try:
        binary = build_test_binary(output)
    except Exception as error:
        report["error_type"] = type(error).__name__
        if isinstance(error, subprocess.CalledProcessError):
            report["exit_code"] = error.returncode
        path.write_text(json.dumps(report, indent=2) + "\n")
        raise SystemExit("Could not build the Immich test executable") from None
    report["binary_sha256"] = file_digest(binary)
    report["stage"] = "inspect-runner"
    path.write_text(json.dumps(report, indent=2) + "\n")
    host = json.loads(capture("docker", "info", "--format", "{{json .}}"))
    report["docker"] = {key: host[key] for key in ("Architecture", "NCPU", "MemTotal")}
    sequence = [("serial-1", [all_cases]), ("parallel-1", groups)]
    if not args.one_pair:
        sequence.extend([("parallel-2", groups), ("serial-2", [all_cases])])
    for label, assigned in sequence:
        report["stage"] = label
        path.write_text(json.dumps(report, indent=2) + "\n")
        result = measure(label, assigned, all_cases, binary, output / label)
        report["arms"].append(result)
        path.write_text(json.dumps(report, indent=2) + "\n")
        require(result["passed"], f"Measurement arm failed: {label}")
    images = [worker["image"] for arm in report["arms"] for worker in arm["workers"]]
    require(all(image == images[0] for image in images), "Compose image changed between arms")
    require(report["binary_sha256"] == file_digest(binary), "Test binary changed between arms")
    require(fingerprint(root) == source, "Source changed during the comparison")
    require(capture("git", "rev-parse", "HEAD") == head, "HEAD changed during the comparison")
    report["verified"] = True
    report["stage"] = "complete"
    path.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
