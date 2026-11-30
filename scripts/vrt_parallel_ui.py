"""Run one VRT UI lane using two simulators owned by the checkout."""

import signal
import subprocess
import sys
import tempfile
import uuid
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
from time import monotonic

import simulator_products
import verify
import vrt
import vrt_lanes
from vrt_test_inventory import registered_inventory, require


def run_logged(command, log, requested, *, stderr_log=None):
    require(not requested, "UI worker was interrupted")
    with ExitStack() as stack:
        stream = stack.enter_context(log.open("wb"))
        stderr = subprocess.STDOUT
        if stderr_log is not None:
            stderr = stack.enter_context(stderr_log.open("wb"))
        child = stack.enter_context(
            subprocess.Popen(  # noqa: S603 - fixed tool commands and validated test IDs
                command, stdout=stream, stderr=stderr, start_new_session=True
            )
        )
        try:
            # Leave time for vrt.sh to shut down both of its simulators.
            status = verify.wait_check(child, requested, grace_seconds=1)
        finally:
            if child.poll() is None:
                verify.wait_check(child, [signal.SIGTERM], grace_seconds=1)
    logs = log.name if stderr_log is None else f"{log.name} and {stderr_log.name}"
    require(status == 0, f"{log.parent.name} failed with exit {status}; see {logs}")


def run_worker(directory, cases, device, source, copies, boot, requested):
    products = copies / directory.name
    run_logged(["/bin/cp", "-cR", str(source), str(products)], directory / "copy.log", requested)
    run = simulator_products.prepare_vrt(products, directory)
    if boot:
        run_logged(
            ["simslim", "on", device, "--profile", "VRT/simslim.json"],
            directory / "slim.log",
            requested,
        )
    run_logged(
        ["simslim", "verify", device, "--profile", "VRT/simslim.json", "--json"],
        directory / "verify-profile.log",
        requested,
        stderr_log=directory / "verify-profile.stderr.log",
    )
    run_logged(
        [
            "xcodebuild",
            "-xctestrun",
            str(run),
            "-destination",
            f"platform=iOS Simulator,id={device}",
            "-parallel-testing-enabled",
            "NO",
            "-maximum-concurrent-test-simulator-destinations",
            "1",
            *[f"-only-testing:{case}" for case in cases],
            "-resultBundlePath",
            str(directory / "Tests.xcresult"),
            "test-without-building",
        ],
        directory / "xcodebuild.log",
        requested,
    )


def run_lane(artifacts, scope, products, primary, secondary):
    require(uuid.UUID(primary) != uuid.UUID(secondary), "UI workers require distinct simulators")
    registered = registered_inventory(vrt_lanes.read(artifacts / "registered-tests.json"))
    groups = vrt_lanes.ui_workers(registered, scope)
    roots = vrt_lanes.worker_directories(artifacts)
    for directory in roots:
        directory.mkdir(parents=True)
    with (
        verify.termination_signals() as requested,
        tempfile.TemporaryDirectory(
            dir=vrt.ROOT / "DerivedData", prefix="VRTWorkerProducts-"
        ) as temporary,
        ThreadPoolExecutor(max_workers=2) as pool,
    ):
        results = [
            pool.submit(
                run_worker,
                directory,
                group,
                device,
                products,
                Path(temporary),
                index == 1,
                requested,
            )
            for index, (directory, group, device) in enumerate(
                zip(roots, groups, (primary, secondary), strict=True)
            )
        ]
        failures = []
        for directory, result in zip(roots, results, strict=True):
            error = result.exception()
            if error is not None:
                failures.append(f"{directory.name}: {error}")
        require(not failures, "\n".join(failures))
    require(not requested, "UI lane was interrupted")


def shutdown_device(device, cancellation):
    command = ["xcrun", "simctl", "shutdown", device]
    deadline = None
    # Stay in the lane's process group for the verifier's final cancellation.
    with subprocess.Popen(command) as child:  # noqa: S603
        while True:
            try:
                code = child.wait(timeout=0.1)
                break
            except subprocess.TimeoutExpired:
                pass
            if deadline is None and cancellation.is_file():
                # Reserve time for the shell to report and unlock before the outer grace expires.
                deadline = monotonic() + 2
            if deadline is not None and monotonic() >= deadline:
                child.kill()
                child.wait()
                raise subprocess.TimeoutExpired(command, 2)
    require(code == 0, f"simctl shutdown exited with status {code}")


if __name__ == "__main__":
    try:
        if len(sys.argv) == 4 and sys.argv[1] == "shutdown-device":
            shutdown_device(sys.argv[2], Path(sys.argv[3]))
            sys.exit(0)
        artifacts_arg, scope_arg, products_arg, primary_arg, secondary_arg = sys.argv[1:]
        run_lane(
            Path(artifacts_arg), scope_arg, Path(products_arg).resolve(), primary_arg, secondary_arg
        )
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
