"""Run one native XCTest worker with a deadline and process group cleanup."""

import subprocess
import sys

from scripts.lib.verify import termination_signals, wait_check


def run_worker(seconds, command):
    with termination_signals() as requested:
        if requested:
            return 128 + requested[0]
        process = subprocess.Popen(command, start_new_session=True)  # noqa: S603 - argv from the test launcher
        result = wait_check(process, requested, grace_seconds=2, timeout_seconds=seconds)
    if result == 124:
        print(f"Native XCTest worker exceeded its {seconds:g}-second deadline.", file=sys.stderr)
    return result


if __name__ == "__main__":
    sys.exit(run_worker(float(sys.argv[1]), sys.argv[2:]))
