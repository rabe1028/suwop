"""Verify the current Immich release on two isolated environments on one runner."""

import concurrent.futures
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import contextmanager, suppress
from pathlib import Path
from uuid import uuid4

from scripts.lib.verify import fingerprint, signal_group, termination_signals, wait_check

ROOT = Path(__file__).resolve().parents[2]
PLAN = ROOT / "scripts/immich/immich-integration-workers.json"
SERVER = {"major": 3, "minor": 3, "patch": 3, "prerelease": None}
RESULT = re.compile(r"^test ([\w:]+) \.\.\. (ok|FAILED|ignored)$", re.MULTILINE)
TEST_START = re.compile(rb"^test ([a-zA-Z0-9_:]+) \.\.\. ")
STAGE_LINE = re.compile(rb"^Suwop Immich stage: ([a-z-]+)$")
STAGES = {
    "compose-config",
    "compose-up",
    "loopback-port",
    "bootstrap",
    "server-identity",
    "inventory",
    "test-run",
}
CARGO_FAILURES = {
    "lockfile-update-required": (
        r"lock ?file .* needs to be updated|cannot (?:update|create) the lock file .* --locked"
    ),
    "dependency-download": r"failed to (?:download|fetch|get)",
    "disk-space": r"no space left on device",
    "rust-version": r"requires rustc|rustc .* is not supported",
    "native-library-missing": r"library not found|unable to find library|cannot find -l",
    "undefined-symbol": r"undefined (?:symbol|reference)",
    "duplicate-symbol": r"duplicate symbol|multiple definition",
    "linker-failed": r"linking with .* failed|linker .* not found|linker command failed",
    "rustc-terminated": r"signal: [0-9]+|could not execute process",
    "manifest-invalid": r"failed to parse (?:the )?manifest|missing a .?package.? section",
    "manifest-unreadable": r"manifest path .* does not exist|failed to read .*Cargo\.toml",
    "workspace-member-unavailable": r"failed to load manifest for workspace member",
    "dependency-resolution": r"failed to select a version for|no matching package named",
    "custom-build-failed": r"failed to run custom build command",
}
TEST_FAILURES = {
    "peer-disconnected": r"peer disconnected|connection reset by peer",
    "connection-refused": r"connection refused",
    "timeout": r"timed? ?out|timeout",
    "assertion": r"assertion .* failed|assertion failed",
    "disk-space": r"no space left on device",
    "metadata-queue-paused-or-unavailable": (
        r"metadata queue (?:metadataExtraction|sidecar) is unavailable or paused"
    ),
    "metadata-queue-failed-jobs": (
        r"metadata queue (?:metadataExtraction|sidecar) contains failed jobs"
    ),
    "transport-failure": r"transport failure",
    "missing-durable-visibility-intent": r"visibility preparation produced no durable intent:",
}
COMPOSE_FAILURES = {
    "dependency-failed": r"dependency failed to start",
    "unhealthy-service": r"\bis unhealthy\b",
    "container-exited": r"\bexited(?: with)?(?: \(\d+\)| [0-9]+)|unexpectedly exited",
    "port-unavailable": r"port is already allocated|address already in use",
    "image-unavailable": r"no such image|image .* not found",
    "docker-unavailable": r"cannot connect to the docker daemon|docker daemon is not running",
}
SETUP_FAILURES = {
    "worker-project-already-exists": r"Immich worker project already exists",
    "docker-inventory-timeout": r"TimeoutExpired: Command .*docker.* timed out",
    "docker-inventory-unavailable": r"CalledProcessError: Command .*docker.* returned non-zero",
    "docker-unavailable": COMPOSE_FAILURES["docker-unavailable"] + r"|Docker is required",
}
RUST_LOCATION = re.compile(r"(crates/[\w/.-]+\.rs):(\d+):(\d+)")
ERROR_LITERAL = re.compile(r'^Error: "([^"\\\n]{1,160})"$', re.MULTILINE)
HTTP_ERROR_STATUS = re.compile(
    r'^Error: "(?:[^"\r\n]{1,150} HTTP |fixture HTTP [A-Z]+ [^"\r\n]+: )([1-5][0-9]{2})"$',
    re.MULTILINE,
)
TYPE_MISMATCH = re.compile(
    r"expected `([\w:<> &*',()\[\];!?+.-]{1,96})`, found `([\w:<> &*',()\[\];!?+.-]{1,96})`",
    re.ASCII,
)
TEST_ROOT = ROOT / "crates/suwop-core/tests"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def emit(path, record):
    path.write_text(json.dumps(record, indent=2) + "\n")


def matching_failure_codes(output, patterns):
    return [code for code, pattern in patterns.items() if re.search(pattern, output, re.IGNORECASE)]


def committed_test_errors(output):
    """Report matching source literals without publishing strings assembled at runtime."""
    messages = set(ERROR_LITERAL.findall(output))
    if not messages:
        return []
    paths = [
        TEST_ROOT / "immich_live.rs",
        TEST_ROOT / "immich_archive/live.rs",
        *(TEST_ROOT / "immich_live").rglob("*.rs"),
    ]
    source = "\n".join(path.read_text() for path in paths)
    return sorted(message for message in messages if f'"{message}"' in source)[:32]


def worker_failure_details(stage, output, project):
    if stage == "compose-up":
        return {"compose_failure": compose_failure(output, project)}
    if stage == "compose-config":
        return {"setup_reasons": matching_failure_codes(output, SETUP_FAILURES)}
    if stage == "bootstrap":
        return {
            "bootstrap_http_statuses": sorted(
                set(re.findall(r"^bootstrap failed: HTTP ([45]\d\d):", output, re.MULTILINE))
            )
        }
    if stage == "test-run":
        _, _, test_output = ("\n" + output).partition("\nSuwop Immich stage: test-run\n")
        return {
            "reasons": matching_failure_codes(test_output, TEST_FAILURES),
            "assertion_locations": sorted(set(RUST_LOCATION.findall(test_output)))[:32],
            "test_errors": committed_test_errors(test_output),
            "test_http_statuses": sorted(set(HTTP_ERROR_STATUS.findall(test_output)))[:32],
        }
    return {}


def run_preflight(command, requested, **options):
    if requested:
        raise SystemExit(128 + requested[0])
    with subprocess.Popen(command, start_new_session=True, **options) as process:  # noqa: S603
        status = wait_check(process, requested, grace_seconds=1.5)
    if requested:
        raise SystemExit(128 + requested[0])
    return status


def build_binary(scratch, evidence, requested):
    command = [
        "cargo",
        "test",
        "--locked",
        "-p",
        "suwop-core",
        "--test",
        "immich_live",
        "--no-run",
        "--message-format=json",
    ]
    messages = scratch / "cargo.jsonl"
    with (scratch / "compile.log").open("w") as diagnostics, messages.open("w") as output:
        status = run_preflight(
            command,
            requested,
            cwd=ROOT,
            stdout=output,
            stderr=diagnostics,
        )
    rows = [json.loads(line) for line in messages.read_text().splitlines()]
    if status:
        diagnostics = []
        unspanned_errors = []
        for row in rows:
            if row["reason"] != "compiler-message" or row["message"]["level"] != "error":
                continue
            message = row["message"]
            code = (message.get("code") or {}).get("code")
            locations = []
            for span in message["spans"]:
                path = (ROOT / span["file_name"]).resolve()
                if span["is_primary"] and path.is_relative_to(ROOT):
                    location = {
                        "path": str(path.relative_to(ROOT)),
                        "line": span["line_start"],
                        "code": code,
                    }
                    if code == "E0308" and (
                        types := TYPE_MISMATCH.fullmatch(span.get("label") or "")
                    ):
                        location.update(expected_type=types[1], found_type=types[2])
                    locations.append(location)
            diagnostics.extend(locations)
            if not locations:
                rendered = message.get("rendered") or message["message"]
                unspanned_errors.append(
                    {
                        "code": code,
                        "reasons": matching_failure_codes(rendered, CARGO_FAILURES)
                        or ["compiler-error-without-workspace-location"],
                    }
                )
        emit(
            evidence / "compile-result.json",
            {
                "exit_code": status,
                "errors": diagnostics[:32],
                "unspanned_errors": unspanned_errors[:32],
                "reasons": matching_failure_codes(
                    (scratch / "compile.log").read_text(), CARGO_FAILURES
                ),
            },
        )
        raise ValueError(f"Immich test compilation failed; see {evidence / 'compile-result.json'}")
    binaries = [
        Path(row["executable"]).resolve()
        for row in rows
        if row["reason"] == "compiler-artifact"
        and row["target"]["name"] == "immich_live"
        and row.get("executable")
    ]
    require(len(binaries) == 1 and binaries[0].is_file(), "Expected one Immich test executable")
    return binaries[0]


@contextmanager
def pull_images_while_preparing(environment, requested):
    if requested:
        raise SystemExit(128 + requested[0])
    # Pulling the pinned images does not use Cargo's build output or start any workers.
    with subprocess.Popen(
        ["/bin/bash", "scripts/immich/immich-integration-test.sh", "--pull-current"],
        cwd=ROOT,
        env=environment,
        start_new_session=True,
    ) as pull:
        try:
            yield
        except BaseException:
            wait_check(pull, requested or [signal.SIGTERM], grace_seconds=1.5)
            raise
        status = wait_check(pull, requested, grace_seconds=1.5)
    if requested:
        raise SystemExit(128 + requested[0])
    require(status == 0, "Could not obtain the pinned Immich images")


def inventory(path):
    return listed_tests(path.read_text())


def listed_tests(output):
    return [line.removesuffix(": test") for line in output.splitlines() if line.endswith(": test")]


def verify_binary_plan(binary, all_cases, groups, evidence, requested):
    def discover(args):
        with tempfile.TemporaryFile(mode="w+") as output:
            status = run_preflight(
                [str(binary), "--ignored", "--list", *args],
                requested,
                cwd=ROOT / "crates/suwop-core",
                stdout=output,
            )
            require(status == 0, "Could not list the compiled Immich test inventory")
            output.seek(0)
            return sorted(listed_tests(output.read()))

    available = discover([])
    emit(evidence / "compiled-inventory.json", {"expected": sorted(all_cases), "actual": available})
    require(available == sorted(all_cases), "Compiled Immich inventory differs from the shard plan")
    for number, group in enumerate(groups, 1):
        require(
            discover(["--exact", *sorted(group)]) == sorted(group),
            f"Compiled binary did not select exactly worker {number}'s assigned cases",
        )


def project_is_empty(project, capture=None):
    docker = shutil.which("docker")
    if docker is None:
        raise ValueError("Docker is required for the Immich test environments")
    capture = capture or subprocess.check_output
    label = f"label=com.docker.compose.project={project}"
    for args in (("ps", "-aq"), ("volume", "ls", "-q"), ("network", "ls", "-q")):
        command = [docker, *args, "--filter", label]
        if capture(command, text=True, timeout=4).strip():
            return False
    return True


def compose_failure(output, project):
    service = rf"\b{re.escape(project)}-(immich-server|database|redis)-\d+"
    failure = r"\s+(?:is\s+)?(unhealthy|error|exited)\b"
    return {
        "reasons": matching_failure_codes(output, COMPOSE_FAILURES),
        "services": sorted(set(re.findall(service + failure, output, re.IGNORECASE))),
    }


def stream_worker_output(number, selected, source, finished):
    """Tail the local worker log and publish only known stages and assigned case IDs."""
    case_names = {case.encode(): case for case in selected}
    stage = "launch"
    started = set()
    pending = b""
    report_progress = True

    def publish(detail):
        nonlocal report_progress
        if report_progress:
            try:
                print(f"Worker {number}: {detail}", flush=True)
            except OSError:
                report_progress = False

    while True:
        worker_finished = finished.is_set()
        try:
            chunk = source.read1()
        except OSError:
            return stage, False
        if not chunk:
            if worker_finished:
                return stage, True
            finished.wait(0.1)
            continue
        complete, separator, pending = (pending + chunk).rpartition(b"\n")
        # libtest flushes a partial line before running each serial case.
        for line in [*(complete + separator).splitlines(keepends=True), pending]:
            if match := STAGE_LINE.fullmatch(line.removesuffix(b"\n")):
                name = match[1].decode()
                if line.endswith(b"\n") and name in STAGES:
                    stage = name
                    publish(stage)
            if match := TEST_START.match(line):
                case = case_names.get(match[1])
                if case is not None and case not in started:
                    started.add(case)
                    publish(f"running {case}")


def worker_cleanup(project, env, requested):
    cancellation_deadline = None

    def capture(command, *, timeout, check=True, **options):
        nonlocal cancellation_deadline
        deadline = time.monotonic() + timeout
        with subprocess.Popen(  # noqa: S603
            command,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
            **options,
        ) as process:
            while True:
                now = time.monotonic()
                if requested and cancellation_deadline is None:
                    # Leave the outer verifier time to reap the coordinator.
                    cancellation_deadline = now + 2.5
                remaining = min(deadline, cancellation_deadline or deadline) - now
                if remaining <= 0:
                    signal_group(process, signal.SIGKILL)
                    raise subprocess.TimeoutExpired(command, timeout)
                try:
                    output, _ = process.communicate(timeout=min(remaining, 0.1))
                    break
                except subprocess.TimeoutExpired:
                    continue
            if check and process.returncode:
                raise subprocess.CalledProcessError(process.returncode, command)
            return output

    try:
        command = ["/bin/bash", "scripts/immich/immich-integration-test.sh", "--cleanup-worker"]
        capture(command, cwd=ROOT, env=env, timeout=20, check=False)
        return "verified-empty" if project_is_empty(project, capture) else "resources-remain"
    except subprocess.TimeoutExpired as error:
        if error.cmd[0] == "/bin/bash":
            return "cleanup-timeout"
        return f"inventory-timeout-{error.cmd[1]}"
    except (OSError, ValueError, subprocess.CalledProcessError):
        return "docker-unavailable"


def worker(number, selected, all_cases, binary, environment, scratch, evidence, requested):
    selection = scratch / f"selection-{number}.txt"
    selection.write_text("".join(f"{case}\n" for case in sorted(selected)))
    worker_evidence = evidence / f"worker-{number}"
    worker_evidence.mkdir()
    ownership = scratch / f"worker-{number}.owns-project"
    env = environment | {
        "IMMICH_TEST_PROJECT": f"{environment['IMMICH_TEST_PROJECT']}-{number}",
        "SUWOP_NATIVE_LIVE_EVIDENCE_DIR": str(worker_evidence),
        "SUWOP_IMMICH_WORKER_SUPERVISOR_PID": str(os.getpid()),
        "SUWOP_IMMICH_WORKER_OWNERSHIP": str(ownership),
    }
    project = env["IMMICH_TEST_PROJECT"]
    if requested:
        return
    log = scratch / f"worker-{number}.log"
    finished = threading.Event()
    orphaned = False
    try:
        with (
            log.open("wb", buffering=0) as stream,
            log.open("rb") as reader,
            subprocess.Popen(  # noqa: S603
                [
                    "/bin/bash",
                    "scripts/immich/immich-integration-test.sh",
                    "--worker",
                    str(binary),
                    str(selection),
                ],
                cwd=ROOT,
                env=env,
                stdout=stream,
                stderr=subprocess.STDOUT,
                start_new_session=True,
            ) as process,
            concurrent.futures.ThreadPoolExecutor(max_workers=1) as logger,
        ):
            try:
                progress = logger.submit(stream_worker_output, number, selected, reader, finished)
                exit_code = wait_check(process, requested, grace_seconds=1.5)
            finally:
                finished.set()
                # A returned leader can leave descendants that bypass shell teardown.
                orphaned = signal_group(process, signal.SIGKILL) and not requested
            if orphaned:
                exit_code = exit_code or 1
            stage, log_complete = progress.result()
    finally:
        cleanup = worker_cleanup(project, env, requested) if ownership.is_file() else "not-started"
    try:
        output = log.read_text(errors="replace")
    except OSError:
        output = ""
        log_complete = False
    results = RESULT.findall(output)
    receipt = {
        "worker": number,
        "project": project,
        "expected": sorted(selected),
        "results": results,
        "exit_code": exit_code,
        "stage": stage,
        "cleanup": cleanup,
        "diagnostic_log_complete": log_complete,
        "worker_descendants_outlived_shell": orphaned,
    }
    if cleanup not in ("verified-empty", "not-started"):
        receipt["cleanup_command"] = [
            "env",
            f"IMMICH_TEST_PROJECT={project}",
            "IMMICH_VERSION=v3.3.3",
            "IMMICH_TEST_PORT=0",
            "bash",
            "scripts/immich/immich-integration-test.sh",
            "--cleanup-worker",
        ]
    if exit_code:
        receipt.update(worker_failure_details(stage, output, project))
    emit(worker_evidence / "worker-result.json", receipt)
    require(
        cleanup in ("verified-empty", "not-started"),
        f"Worker {number} cleanup could not be verified: {cleanup}; "
        f"see {worker_evidence / 'worker-result.json'} to finish teardown of {project}",
    )
    if requested:
        return
    require(log_complete, f"Could not preserve worker {number}'s diagnostic log")
    require(
        exit_code == 0,
        f"Worker {number} exited {exit_code} during {stage}",
    )
    require(cleanup == "verified-empty", f"Worker {number} did not claim its Compose project")
    require(
        sorted(results) == [(case, "ok") for case in sorted(selected)],
        f"Worker {number} did not pass its exact assigned cases",
    )
    require(
        sorted(inventory(worker_evidence / "applicable-tests.txt")) == sorted(all_cases),
        f"Worker {number} saw a different full release inventory",
    )
    require(
        sorted(inventory(worker_evidence / "worker-tests.txt")) == sorted(selected),
        f"Worker {number} saw a different assigned inventory",
    )
    require(
        json.loads((worker_evidence / "server-version.json").read_text()) == SERVER,
        f"Worker {number} used a different server release",
    )
    print(f"Worker {number}: all {len(results)} assigned cases passed", flush=True)


def verify_worker_results(futures, requested):
    failures = [failure for future in futures if (failure := future.exception()) is not None]
    if requested:
        with suppress(OSError):
            for failure in failures:
                print(failure, flush=True)
        raise SystemExit(128 + requested[0])
    if failures:
        raise BaseExceptionGroup("Immich worker failures", failures)


def main(requested):
    require(Path.cwd() == ROOT, "Run from the repository root")
    require(os.environ.get("IMMICH_VERSION") == "v3.3.3", "Parallel gate requires v3.3.3")
    evidence = Path(os.environ["SUWOP_NATIVE_LIVE_EVIDENCE_DIR"]).resolve()
    require(
        not evidence.is_relative_to(ROOT), "Keep Immich worker evidence outside the source checkout"
    )
    evidence.mkdir(parents=True, exist_ok=True)
    require(not any(evidence.iterdir()), "Immich evidence directory must be empty")
    raw_groups = json.loads(PLAN.read_text())
    require(len(raw_groups) == 2 and all(raw_groups), "Expected two nonempty Immich shards")
    groups = [set(group) for group in raw_groups]
    all_cases = set.union(*groups)
    require(
        sum(map(len, raw_groups)) == len(all_cases) == 18,
        "Immich shards must partition the 18 required cases exactly once",
    )
    environment = os.environ.copy()
    base = environment.get("IMMICH_TEST_PROJECT", "suwop-ci-current")
    require(re.fullmatch(r"suwop-[a-z0-9-]+", base), "Expected an isolated Suwop project prefix")
    environment.update(
        IMMICH_TEST_PROJECT=f"{base}-{uuid4().hex[:8]}",
        IMMICH_TEST_PORT="0",
        KEEP_IMMICH_TEST_ENV="0",
    )
    scratch = Path(tempfile.mkdtemp(prefix="suwop-immich-workers-"))
    print(f"Immich worker diagnostics: {scratch}", flush=True)
    source = fingerprint(ROOT)
    report = {"source": source, "release": "v3.3.3", "passed": False}
    emit(evidence / "parallel-result.json", report)
    with tempfile.TemporaryDirectory(dir=scratch) as executable_directory:
        binary = Path(executable_directory) / "immich_live"
        with pull_images_while_preparing(environment, requested):
            shutil.copy2(build_binary(scratch, evidence, requested), binary)
            with binary.open("rb") as compiled:
                digest = hashlib.file_digest(compiled, "sha256").hexdigest()
            verify_binary_plan(binary, all_cases, groups, evidence, requested)
        with concurrent.futures.ThreadPoolExecutor(max_workers=len(groups)) as pool:
            futures = [
                pool.submit(
                    worker,
                    number,
                    group,
                    all_cases,
                    binary,
                    environment,
                    scratch,
                    evidence,
                    requested,
                )
                for number, group in enumerate(groups, 1)
            ]
        verify_worker_results(futures, requested)
        with binary.open("rb") as compiled:
            require(
                hashlib.file_digest(compiled, "sha256").hexdigest() == digest,
                "Immich test executable changed during verification",
            )
    require(fingerprint(ROOT) == source, "Source changed during verification")
    if requested:
        raise SystemExit(128 + requested[0])
    report.update(passed=True, tests=len(all_cases), binary_sha256=digest)
    emit(evidence / "parallel-result.json", report)


if __name__ == "__main__":
    if sys.argv[1:] == ["--require-empty-project"]:
        require(
            project_is_empty(os.environ["IMMICH_TEST_PROJECT"]),
            "Immich worker project already exists",
        )
    else:
        require(len(sys.argv) == 1, "Unknown Immich parallel gate invocation")
        with termination_signals((signal.SIGINT, signal.SIGTERM, signal.SIGHUP)) as requested:
            main(requested)
