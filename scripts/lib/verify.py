#!/usr/bin/env -S uv run --no-project --script
"""Run checks with complete disk logs and compact, source-bound JSON evidence."""

import argparse
import contextlib
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

VERIFICATION_DIR = Path(".tools/verification")
DEFAULT_KEEP = 20
HOST_VRT_CLEANUP_GRACE = 60
SINGLE_VRT_CLEANUP_GRACE = 15


def capture(argv, cwd):
    return subprocess.check_output(argv, cwd=cwd).decode().strip()  # noqa: S603


def fingerprint(root):
    names = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],  # noqa: S607
        cwd=root,
    ).split(b"\0")
    digest = hashlib.sha256()
    for name in sorted(set(names) - {b""}):
        path = root / os.fsdecode(name)
        digest.update(name + b"\0")
        if path.is_symlink():
            digest.update(b"link:" + os.fsencode(os.readlink(path)))
        elif path.is_file():
            digest.update(str(path.stat().st_mode).encode())
            with path.open("rb") as source:
                for chunk in iter(lambda: source.read(1024 * 1024), b""):
                    digest.update(chunk)
        else:
            digest.update(b"missing")
        digest.update(b"\0")
    return digest.hexdigest()


def write_report(path, report):
    temporary = path.with_suffix(".tmp")
    temporary.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    temporary.replace(path)


def prune_runs(root, keep):
    directory = root / VERIFICATION_DIR
    if directory.is_symlink() or directory.parent.is_symlink() or not directory.is_dir():
        return 0
    runs = []
    for run in directory.iterdir():
        if not re.fullmatch(r"[a-zA-Z0-9_-]+-[a-z0-9_]{8}", run.name):
            continue
        receipt, log = run / "result.json", run / "output.log"
        if (
            run.is_symlink()
            or not run.is_dir()
            or any(path.is_symlink() or not path.is_file() for path in (receipt, log))
        ):
            continue
        try:
            if set(run.iterdir()) != {receipt, log}:
                continue
            report = json.loads(receipt.read_text())
            if (
                isinstance(report, dict)
                and report.get("cwd") == str(root)
                and report.get("report") == str(receipt)
                and report.get("log") == str(log)
                and report.get("status") in ("passed", "failed", "cancelled", "source_changed")
            ):
                runs.append((run.stat().st_mtime_ns, run))
        except (OSError, ValueError):
            continue
    removed = 0
    for _, run in sorted(runs, reverse=True)[keep:]:
        with contextlib.suppress(FileNotFoundError):
            shutil.rmtree(run)
            removed += 1
    return removed


@contextlib.contextmanager
def termination_signals(signals=(signal.SIGINT, signal.SIGTERM)):
    # Record requests even during Popen, before the child's PID is available.
    requested = []

    def request(signum, _frame):
        if not requested:
            requested.append(signum)

    previous = {sig: signal.signal(sig, request) for sig in signals}
    try:
        yield requested
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)


def signal_group(process, signum):
    try:
        os.killpg(process.pid, signum)
    except ProcessLookupError:
        return False
    except PermissionError as error:
        # Darwin can report EPERM for an exited group containing only zombies.
        # Never treat a live or uninspectable group as successfully terminated.
        if process.poll() is None:
            if signum == 0:
                return True  # EPERM proves existence; wait for the leader to exit.
            error.add_note("Process group leader has not exited")
            raise
        states = subprocess.check_output(
            ["ps", "-axo", "pgid=,stat="],  # noqa: S607
            text=True,
        ).splitlines()
        group = [row.split()[1] for row in states if row.split()[0] == str(process.pid)]
        if any(not state.startswith("Z") for state in group):
            error.add_note(f"Process group states: {group}")
            raise
        return False
    return True


def wait_check(process, requested, *, grace_seconds=5, timeout_seconds=None):
    deadline = time.monotonic() + timeout_seconds if timeout_seconds is not None else None
    timed_out = False
    while not requested:
        try:
            code = process.wait(timeout=0.1)
        except subprocess.TimeoutExpired:
            if deadline is not None and time.monotonic() >= deadline:
                timed_out = True
                break
            continue
        if not requested:
            return code
    signum = requested[0] if requested else signal.SIGTERM
    signal_group(process, signum)
    deadline = time.monotonic() + grace_seconds
    # Reap the leader, but also give its descendants time to finish cleanup.
    while time.monotonic() < deadline:
        process.poll()
        if not signal_group(process, 0):
            break
        time.sleep(0.05)
    signal_group(process, signal.SIGKILL)
    process.wait()
    return 124 if timed_out else 128 + signum


def run_check(root, label, command):
    with termination_signals() as requested:
        return record_check(root, label, command, requested)


def cleanup_grace(command):
    # Allow the 25s worker creation, up to five 5s simctl calls, and the receipt.
    if "vrt-ci-host" in command or tuple(command[-2:]) == ("--ci-lane", "host-snapshots"):
        return HOST_VRT_CLEANUP_GRACE
    if any(
        argument in {"vrt", "vrt-capture", "vrt-record"}
        or argument.startswith("vrt-ci-ui-")
        or Path(argument).name == "vrt.sh"
        for argument in command
    ):
        return SINGLE_VRT_CLEANUP_GRACE
    return 5


def record_check(root, label, command, requested):
    directory = root / VERIFICATION_DIR
    directory.mkdir(parents=True, exist_ok=True)
    try:
        prune_runs(root, DEFAULT_KEEP - 1)
    except OSError as error:
        print(f"Could not prune verification runs: {error}", file=sys.stderr)
    output = Path(tempfile.mkdtemp(prefix=label + "-", dir=directory))
    report_path = output / "result.json"
    before = fingerprint(root)
    report = {
        "status": "running",
        "cwd": str(root),
        "head": capture(["git", "rev-parse", "HEAD"], root),
        "source_before": before,
        "command": command,
        "environment": {
            key: os.environ[key]
            for key in (
                "DEVELOPER_DIR",
                "CARGO_BUILD_JOBS",
                "CARGO_INCREMENTAL",
                "CARGO_PROFILE_DEV_DEBUG",
                "CARGO_PROFILE_TEST_DEBUG",
                "SUWOP_CLEAN_CHECK",
                "SUWOP_VRT_HOST_WORKERS",
            )
            if key in os.environ
        },
        "log": str(output / "output.log"),
        "report": str(report_path),
    }
    write_report(report_path, report)
    print(json.dumps({"status": "running", "report": str(report_path)}), flush=True)
    started = time.monotonic()
    with (output / "output.log").open("wb") as log:
        if requested:
            code = 128 + requested[0]
        else:
            try:
                process = subprocess.Popen(  # noqa: S603
                    command, cwd=root, stdout=log, stderr=subprocess.STDOUT, start_new_session=True
                )
            except OSError as error:
                log.write(str(error).encode())
                code = 127
            else:
                code = wait_check(process, requested, grace_seconds=cleanup_grace(command))
    after = fingerprint(root)
    status = "passed" if code == 0 and before == after else "failed" if code else "source_changed"
    if requested:
        status = "cancelled"
        code = 128 + requested[0]
        report["termination_signal"] = requested[0]
    report.update(
        status=status,
        exit_code=code,
        source_after=after,
        elapsed_seconds=round(time.monotonic() - started, 2),
    )
    failure_tail = None
    if status != "passed":
        # Bound both bytes and lines; the complete raw output stays on disk.
        with (output / "output.log").open("rb") as log:
            log.seek(max(0, log.seek(0, 2) - 6000))
            failure_tail = log.read().decode(errors="replace").splitlines()[-30:]
    write_report(report_path, report)
    print(json.dumps(report, ensure_ascii=False))
    if failure_tail is not None:
        print(failure_tail)
    return code if code > 0 else 128 - code if code < 0 else 0 if before == after else 3


def ci_summary(root, run_id, expected_head):
    data = json.loads(
        capture(
            [
                "gh",
                "run",
                "view",
                run_id,
                "--json",
                "databaseId,headSha,status,conclusion,jobs,url",
            ],
            root,
        )
    )
    result = {key: value for key, value in data.items() if key != "jobs"}
    result["jobs"] = [
        {key: job[key] for key in ("databaseId", "name", "status", "conclusion")}
        for job in data["jobs"]
    ]
    result["head_matches"] = data["headSha"] == expected_head
    print(json.dumps(result, ensure_ascii=False))
    if not result["head_matches"]:
        return 3
    if data["status"] != "completed":
        return 2
    return 0 if data["conclusion"] == "success" else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    run = commands.add_parser("run")
    run.add_argument("--label", required=True)
    run.add_argument("command", nargs=argparse.REMAINDER)
    ci = commands.add_parser("ci")
    ci.add_argument("run_id")
    ci.add_argument("--expected-head", required=True)
    prune = commands.add_parser("prune", help="Remove old completed verification runs")
    prune.add_argument("--keep", type=int, default=DEFAULT_KEEP)
    args = parser.parse_args()
    root = Path(capture(["git", "rev-parse", "--show-toplevel"], Path.cwd()))
    if args.mode == "prune":
        if args.keep < 0:
            prune.error("--keep must be non-negative")
        print(json.dumps({"pruned": prune_runs(root, args.keep)}))
        return 0
    if args.mode == "ci":
        if not args.run_id.isdecimal() or not re.fullmatch(r"[a-f0-9]{40}", args.expected_head):
            parser.error("ci requires a numeric run ID and full expected commit SHA")
        return ci_summary(root, args.run_id, args.expected_head)
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not re.fullmatch(r"[a-zA-Z0-9_-]+", args.label) or not command:
        parser.error("run requires a simple label and a command after --")
    return run_check(root, args.label, command)


if __name__ == "__main__":
    sys.exit(main())
