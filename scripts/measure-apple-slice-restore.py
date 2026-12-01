"""Measure restoring revision-bound Apple release slices from a completed main push."""

import argparse
import concurrent.futures
import hashlib
import io
import json
import stat
import subprocess
import sys
import time
import zipfile
from datetime import UTC, datetime, timedelta

from apple_slices import TARGETS

REPOSITORY = "rabe1028/suwop"
HISTORICAL_SOURCE = "f414dbb288bf03651005b2ae7ceecc962cc2c9b7"
EQUIVALENT = "9dcc5c0cf947de39ceaa8cac7f7497ad298e93a8"
DIFFERENT = "b661f92298033aa20a8e91d0c6abc1bee345751d"


def api(endpoint):
    command = ["/usr/bin/env", "gh", "api", f"repos/{REPOSITORY}/actions/{endpoint}"]
    return subprocess.check_output(command, timeout=90)  # noqa: S603


def require(condition, message):
    if not condition:
        raise ValueError(message)


def input_hash(revision):
    # The historical control changes Swift/VRT views plus these three VRT-only files.
    excluded_paths = {b"docs/vrt-ci-lanes.md", b"scripts/vrt.py", b"scripts/test_vrt_lanes.py"}
    command = ["/usr/bin/git", "ls-tree", "-r", "--full-tree", "-z", revision]
    entries = subprocess.check_output(command, timeout=30).split(b"\0")  # noqa: S603
    input_entries = []
    for entry in filter(None, entries):
        path = entry.partition(b"\t")[2]
        if not path.startswith((b"App/", b"VRT/")) and path not in excluded_paths:
            input_entries.append(entry)
    require(bool(input_entries), "No tracked release inputs")
    return hashlib.sha256(b"\0".join(input_entries)).hexdigest()


def restore_slice(source, target, record):
    artifact_id = record["id"]
    started = time.monotonic()
    payload = api(f"artifacts/{artifact_id}/zip")
    transferred = time.monotonic()
    require(len(payload) == record["size_in_bytes"], f"Wrong archive size for {target}")
    archive_digest = hashlib.sha256(payload).hexdigest()
    require(record["digest"] == f"sha256:{archive_digest}", f"Wrong archive hash for {target}")
    library_path = f"{target}/libsuwop_ffi.a"
    manifest_path = f"{target}/manifest.json"
    with zipfile.ZipFile(io.BytesIO(payload)) as archive:
        files = [entry for entry in archive.infolist() if not entry.is_dir()]
        require(
            sorted(entry.filename for entry in files) == sorted((library_path, manifest_path))
            and not any(stat.S_ISLNK(entry.external_attr >> 16) for entry in files),
            f"Unexpected archive layout for {target}",
        )
        require(archive.getinfo(manifest_path).file_size <= 4096, "Unexpected manifest size")
        manifest = json.loads(archive.read(manifest_path))
        with archive.open(library_path) as library:
            require(library.read(8) == b"!<arch>\n", f"Expected a static library for {target}")
        with archive.open(library_path) as library:
            digest = hashlib.file_digest(library, "sha256").hexdigest()
    require(
        manifest == {"revision": source, "sha256": digest, "target": target},
        f"Wrong {target} slice",
    )
    return {
        "target": target,
        "artifact_id": artifact_id,
        "archive_bytes": len(payload),
        "archive_sha256": archive_digest,
        "library_sha256": digest,
        "transfer_seconds": round(transferred - started, 3),
        "validation_seconds": round(time.monotonic() - transferred, 3),
    }


def trusted_main_run(run):
    return (
        run["status"] == "completed"
        and run["conclusion"] == "success"
        and run["event"] == "push"
        and run["head_branch"] == "main"
        and run["repository"]["full_name"] == run["head_repository"]["full_name"] == REPOSITORY
        and run["path"] == ".github/workflows/ci.yml"
    )


def eligible_slices(run):
    run_id = run["id"]
    metadata = json.loads(api(f"runs/{run_id}/artifacts?per_page=100"))["artifacts"]
    cutoff = datetime.now(UTC) + timedelta(minutes=2)
    records = {}
    for target in TARGETS:
        matching = [row for row in metadata if row["name"] == f"rust-slice-{target}"]
        if len(matching) != 1:
            return None
        (record,) = matching
        origin = record["workflow_run"]
        if not (
            not record["expired"]
            and datetime.fromisoformat(record["expires_at"]) >= cutoff
            and 0 < record["size_in_bytes"] <= 30 * 1024 * 1024
            and origin["id"] == run_id
            and origin["head_sha"] == run["head_sha"]
            and origin["head_branch"] == "main"
            and origin["repository_id"] == origin["head_repository_id"] == run["repository"]["id"]
        ):
            return None
        records[target] = record
    return records


def select_producer(run_id):
    if run_id is None:
        query = "workflows/ci.yml/runs?branch=main&event=push&status=success&per_page=10"
        runs = json.loads(api(query))["workflow_runs"]
    else:
        run = json.loads(api(f"runs/{run_id}"))
        require(run["id"] == run_id, "Unexpected requested producer run")
        runs = [run]
    for run in runs:
        if trusted_main_run(run) and (records := eligible_slices(run)) is not None:
            return run, records
    raise ValueError("No successful main push has a complete unexpired release slice set")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--producer-run", type=int)
    args = parser.parse_args()
    started = time.monotonic()
    controls = (HISTORICAL_SOURCE, EQUIVALENT, DIFFERENT)
    hashes = {revision: input_hash(revision) for revision in controls}
    require(
        hashes[HISTORICAL_SOURCE] == hashes[EQUIVALENT] != hashes[DIFFERENT],
        "Unexpected control inputs",
    )
    run, records = select_producer(args.producer_run)
    source = run["head_sha"]
    if source not in hashes:
        hashes[source] = input_hash(source)
    restore_started = time.monotonic()
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
        futures = [
            pool.submit(restore_slice, source, target, row) for target, row in records.items()
        ]
        slices = [future.result() for future in futures]
    print(
        json.dumps(
            {
                "producer_run": run["id"],
                "source": source,
                "input_hashes": hashes,
                "slices": slices,
                "planning_seconds": round(restore_started - started, 3),
                "parallel_restore_seconds": round(time.monotonic() - restore_started, 3),
                "production_reuse_proven": False,
            }
        )
    )


if __name__ == "__main__":
    sys.exit(main())
