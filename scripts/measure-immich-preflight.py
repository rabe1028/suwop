"""Compare preflight timing before running the usual two-worker gate."""

import argparse
import json
import os
import re
import signal
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

from verify import fingerprint, termination_signals, wait_check, write_report

ROOT = Path(__file__).resolve().parent.parent
COMMANDS = {
    "compile": [
        "cargo",
        "test",
        "--locked",
        "-p",
        "suwop-core",
        "--test",
        "immich_live",
        "--no-run",
        "--message-format=json",
    ],
    "pull": ["bash", "scripts/immich-integration-test.sh", "--pull-current"],
    "contract": [
        "uv",
        "run",
        "--no-project",
        "python",
        "-B",
        "scripts/immich-integration-workers.py",
    ],
}
PULL_FAILURES = {
    "registry-throttled": r"toomanyrequests|too many requests|\b429\b",
    "registry-authorization": (
        r"unauthorized|authentication required|anonymous token|pull access denied"
    ),
    "image-unavailable": r"manifest unknown|no matching manifest|no such image",
    "docker-unavailable": r"cannot connect to the docker daemon|docker is required",
}
COMPILE_FAILURES = {
    "dependency-download": r"failed to (?:download|fetch|get)",
    "linker-failed": r"linking with .* failed|linker command failed",
}
CONTRACT_FAILURES = {
    "case-or-worker-failure": r"Immich worker failures|test .*FAILED|case list does not match",
    "source-or-binary-changed": r"(?:source|executable) changed during verification",
}
COMMON_FAILURES = {
    "network-timeout": r"timed out|timeout|connection reset|temporary failure in name resolution",
    "disk-space": r"no space left on device",
    "filesystem-permission": r"permission denied|operation not permitted",
}
WORKER_PHASES = {
    "compose-config",
    "compose-up",
    "loopback-port",
    "bootstrap",
    "server-identity",
    "inventory",
    "test-run",
}


class ImageProbeError(ValueError):
    pass


def execute(label, output, environment, requested):
    started = time.monotonic()
    path = output / f"{label}.log"
    if requested:
        return {"exit_code": 128 + requested[0], "seconds": 0}
    with (
        path.open("wb") as log,
        subprocess.Popen(  # noqa: S603 - fixed commands with a private process group
            COMMANDS[label],
            cwd=ROOT,
            env=environment,
            start_new_session=True,
            stdout=log,
            stderr=subprocess.STDOUT,
        ) as process,
    ):
        code = wait_check(process, requested, grace_seconds=1.5 if label != "contract" else 5)
    return {"exit_code": code, "seconds": round(time.monotonic() - started, 3)}


def read(path):
    return json.loads(path.read_text())


def recover_worker_progress(output):
    log = output / "contract.log"
    if not log.is_file():
        return
    plan = read(ROOT / "scripts/immich-integration-workers.json")
    workers = [{}, {}]
    with log.open(errors="replace") as stream:
        for line in stream:
            match = re.fullmatch(r"Worker ([12]): (.+)\n", line)
            if match is None:
                continue
            index = int(match[1]) - 1
            detail = match[2]
            if detail in WORKER_PHASES:
                workers[index]["phase"] = detail
            elif detail.startswith("running ") and detail[8:] in plan[index]:
                workers[index]["case"] = detail[8:]
    write_report(output / "worker-progress.json", {"worker_1": workers[0], "worker_2": workers[1]})


def probe(command, phase, environment, timeout, requested):
    if requested:
        raise ImageProbeError(f"{phase}-interrupted")
    try:
        process = subprocess.Popen(  # noqa: S603 - fixed commands with pinned image references
            command,
            cwd=ROOT,
            env=environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            start_new_session=True,
        )
    except OSError as error:
        raise ImageProbeError(f"{phase}-command-unavailable") from error
    deadline = time.monotonic() + timeout
    with process:
        while not requested and (remaining := deadline - time.monotonic()) > 0:
            try:
                stdout, stderr = process.communicate(timeout=min(0.1, remaining))
            except subprocess.TimeoutExpired:
                continue
            if requested:
                raise ImageProbeError(f"{phase}-interrupted")
            return subprocess.CompletedProcess(command, process.returncode, stdout, stderr)
        wait_check(process, requested or [signal.SIGTERM], grace_seconds=1.5)
    raise ImageProbeError(f"{phase}-{'interrupted' if requested else 'timeout'}")


def image_cache(environment, requested=()):
    recipe = probe(
        ["/bin/bash", "scripts/immich-integration-test.sh", "--list-current-images"],
        "compose-config",
        environment,
        12,
        requested,
    )
    if recipe.returncode:
        raise ImageProbeError("compose-config-invalid")
    images = recipe.stdout.splitlines()
    if not len(images) == len(set(images)) == 3 or any(
        not re.fullmatch(r"[a-z0-9./_-]+:[A-Za-z0-9._-]+@sha256:[a-f0-9]{64}", ref)
        for ref in images
    ):
        raise ImageProbeError("unexpected-pinned-image-list")
    present = {}
    for ref in images:
        name_with_tag, digest = ref.split("@")
        canonical = name_with_tag.rsplit(":", 1)[0] + "@" + digest
        result = probe(
            ["docker", "image", "inspect", "--format", "{{.Id}}", canonical],
            "image-inspect",
            environment,
            8,
            requested,
        )
        if result.returncode and "no such image" not in result.stderr.lower():
            if re.search(PULL_FAILURES["docker-unavailable"], result.stderr, re.IGNORECASE):
                raise ImageProbeError("docker-daemon-unavailable")
            raise ImageProbeError("image-inspect-failed")
        present[canonical] = result.returncode == 0
    return present


def stage_diagnostics(log, label, code):
    report = {}
    if code:
        stage_patterns = {
            "compile": COMPILE_FAILURES,
            "pull": PULL_FAILURES,
            "contract": CONTRACT_FAILURES | PULL_FAILURES | COMPILE_FAILURES,
        }
        report["failure_reasons"] = [
            reason
            for reason, pattern in (COMMON_FAILURES | stage_patterns[label]).items()
            if re.search(pattern, log, re.IGNORECASE)
        ] or ["unclassified"]
    if label == "pull":
        retries = [
            int(delay)
            for delay in re.findall(
                r"^Registry throttled image acquisition; retry \d+/4 after (\d+)s\.$",
                log,
                re.MULTILINE,
            )
        ]
        report.update(registry_retries=len(retries), registry_backoff_requested_s=sum(retries))
    if label == "compile":
        errors = []
        reused, rebuilt = 0, 0
        for line in log.splitlines():
            if not line.startswith("{"):
                continue
            try:
                row = json.loads(line)
            except json.JSONDecodeError:
                continue
            if row.get("reason") == "compiler-artifact":
                reused += row["fresh"] is True
                rebuilt += row["fresh"] is False
            if row.get("reason") != "compiler-message" or row["message"]["level"] != "error":
                continue
            message = row["message"]
            errors.append(
                {
                    "code": (message.get("code") or {}).get("code"),
                    "locations": [
                        {"file": span["file_name"], "line": span["line_start"]}
                        for span in message["spans"]
                        if span["is_primary"]
                        and re.fullmatch(r"crates/[\w/.-]+\.rs", span["file_name"])
                    ][:8],
                }
            )
        report.update(compiler_errors=errors[:16], compiler_error_count=len(errors))
        report.update(cargo_artifacts_reused=reused, cargo_artifacts_rebuilt=rebuilt)
    return report


def save_preflight_stage(output, report, label, stage):
    log = output / f"{label}.log"
    if log.is_file():
        stage.update(stage_diagnostics(log.read_text(errors="replace"), label, stage["exit_code"]))
    report["stages"][label] = stage
    write_report(output / "timing.json", report)


def measure_preflight_stage(label, output, environment, requested):
    began = time.monotonic()
    result = execute(label, output, environment, requested)
    return (began, time.monotonic()), result


def preflight_duration(intervals, serial):
    if serial:
        return sum(end - start for start, end in intervals)
    return max(end for _, end in intervals) - min(start for start, _ in intervals)


def recover_evidence(output):
    recover_worker_progress(output)
    timing = output / "timing.json"
    if not timing.is_file():
        return
    report = read(timing)
    partial = {}
    for label in ("compile", "pull"):
        log = output / f"{label}.log"
        if label not in report["stages"] and log.is_file():
            partial[label] = stage_diagnostics(log.read_text(errors="replace"), label, None)
    if partial:
        report["incomplete_stage_diagnostics"] = partial
        write_report(timing, report)


def main(args, requested):
    output = args.output.resolve()
    if output.is_relative_to(ROOT):
        raise ValueError("Keep timing evidence outside the checkout")
    environment = {
        "IMMICH_VERSION": "v3.3.3",
        "IMMICH_TEST_PORT": "0",
        **os.environ,
        "SUWOP_NATIVE_LIVE_EVIDENCE_DIR": str(output / "evidence"),
    }
    if environment["IMMICH_VERSION"] != "v3.3.3" or environment["IMMICH_TEST_PORT"] != "0":
        raise ValueError(
            "The preflight comparison requires Immich v3.3.3 and a Docker-assigned port"
        )
    output.mkdir(parents=True)
    source = fingerprint(ROOT)
    path = output / "timing.json"
    report = {
        "source": source,
        "order": args.order,
        "passed": False,
        "stages": {},
        "github": {
            "sha": os.environ.get("GITHUB_SHA"),
            "run_id": os.environ.get("GITHUB_RUN_ID"),
            "run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT"),
        },
    }
    write_report(path, report)
    try:
        report["pinned_images_present_before_pull"] = image_cache(environment, requested)
    except ImageProbeError as error:
        report["image_cache_probe"] = str(error)
        write_report(path, report)
        print(json.dumps(report))
        return 128 + requested[0] if requested else 1
    write_report(path, report)
    intervals = []
    serial = args.order == "serial"
    if serial:
        for label in ("compile", "pull"):
            interval, result = measure_preflight_stage(label, output, environment, requested)
            intervals.append(interval)
            save_preflight_stage(output, report, label, result)
            if result["exit_code"] or requested:
                break
    else:
        with ThreadPoolExecutor(max_workers=2) as executor:
            tasks = {
                executor.submit(
                    measure_preflight_stage, label, output, environment, requested
                ): label
                for label in ("compile", "pull")
            }
            for task in as_completed(tasks):
                interval, result = task.result()
                intervals.append(interval)
                save_preflight_stage(output, report, tasks[task], result)
    report["preflight_seconds"] = round(preflight_duration(intervals, serial), 3)
    write_report(path, report)
    if requested:
        return 128 + requested[0]
    if any(stage["exit_code"] for stage in report["stages"].values()):
        print(json.dumps(report))
        return 1
    # The normal gate rechecks its warm preflight before running the contract.
    # Keep that validation separate from the measured preflight.
    report["validation"] = execute("contract", output, environment, requested)
    if report["validation"]["exit_code"] and not requested:
        log = (output / "contract.log").read_text(errors="replace")
        report["validation"].update(
            stage_diagnostics(log, "contract", report["validation"]["exit_code"])
        )
    write_report(path, report)
    if requested or report["validation"]["exit_code"]:
        print(json.dumps(report))
        return 128 + requested[0] if requested else 1
    result = read(output / "evidence" / "parallel-result.json")
    inventory = read(output / "evidence" / "compiled-inventory.json")
    verified = (
        result["passed"] is True
        and result["source"] == fingerprint(ROOT) == source
        and result["tests"] == len(inventory["actual"]) == 18
        and inventory["actual"] == inventory["expected"]
    )
    report["passed"] = verified and not requested
    write_report(path, report)
    if requested:
        report["passed"] = False
        report["interruption_signal"] = requested[0]
        write_report(path, report)
        return 128 + requested[0]
    print(json.dumps(report))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--recover-evidence":
        recover_evidence(Path(sys.argv[2]))
        raise SystemExit(0)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("order", choices=("serial", "overlap"))
    parser.add_argument("output", type=Path)
    with termination_signals((signal.SIGINT, signal.SIGTERM, signal.SIGHUP)) as requested:
        raise SystemExit(main(parser.parse_args(), requested))
