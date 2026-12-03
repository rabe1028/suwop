"""Restore release compiler inputs from a successful main Apple verify job."""

import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import UTC, datetime, timedelta
from pathlib import Path
from zipfile import BadZipFile, ZipFile

import apple_slices
from actions_jobs import carried_job

MAX_ARCHIVE_BYTES = 100 * 1024**2
MAX_UNPACKED_BYTES = 256 * 1024**2


def api(endpoint, *, binary=False, timeout=8):
    gh = shutil.which("gh")
    if not gh:
        raise ValueError("GitHub CLI is unavailable")
    args = [str(Path(gh).absolute()), "api"]
    if binary:
        args.append("--allow-escape-sequences")
    raw = subprocess.check_output(  # noqa: S603 - fixed GitHub API command and validated endpoint
        [*args, endpoint], timeout=timeout
    )
    return raw if binary else json.loads(raw)


def main_runs(lookup, prefix):
    page = 1
    while True:
        runs = lookup(
            f"{prefix}/workflows/ci.yml/runs?branch=main&event=push&per_page=30&page={page}"
        )
        yield from runs["workflow_runs"]
        if len(runs["workflow_runs"]) < 30:
            return
        page += 1


def matching_artifact(repository, key, current_run):
    prefix = f"repos/{repository}/actions"
    deadline = time.monotonic() + 15
    oldest_artifact = datetime.now(UTC) - timedelta(days=1)

    def lookup(endpoint):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise ValueError("Release artifact lookup timed out")
        return api(endpoint, timeout=min(8, remaining))

    for run in main_runs(lookup, prefix):
        run_id, attempt, producer = run["id"], run["run_attempt"], run["head_sha"]
        if (
            run_id == current_run
            or run["head_branch"] != "main"
            or run["event"] != "push"
            or run["path"] != ".github/workflows/ci.yml"
            or run["head_repository"]["full_name"] != repository
            or not re.fullmatch(r"[0-9a-f]{40}", producer)
        ):
            continue
        # A recent partial rerun can publish for a run created much earlier.
        if (
            run.get("status") == "completed"
            and datetime.fromisoformat(run["updated_at"]) < oldest_artifact
        ):
            continue
        run_api = f"{prefix}/runs/{run_id}"
        name_pattern = re.compile(f"apple-release-slices-{producer}-([1-9][0-9]*)-{key}")
        artifacts = lookup(f"{run_api}/artifacts?per_page=100")
        if artifacts["total_count"] != len(artifacts["artifacts"]):
            continue
        candidates = [
            (int(match[1]), item)
            for item in artifacts["artifacts"]
            if (match := name_pattern.fullmatch(item["name"])) and item["expired"] is False
        ]
        if not candidates:
            continue
        jobs = lookup(f"{run_api}/jobs?filter=all&per_page=100")
        if jobs["total_count"] != len(jobs["jobs"]):
            continue
        apple_jobs = [
            job for job in jobs["jobs"] if job["name"] == "Apple verify" and not carried_job(job)
        ]
        if not apple_jobs:
            continue
        latest = max(job["run_attempt"] for job in apple_jobs)
        matches = [job for job in apple_jobs if job["run_attempt"] == latest]
        published = [item for producing_attempt, item in candidates if producing_attempt == latest]
        if not 1 <= latest <= attempt or len(matches) != 1 or len(published) != 1:
            continue
        (job,) = matches
        (artifact,) = published
        origin = artifact["workflow_run"]
        if (
            type(artifact["id"]) is not int
            or artifact["id"] <= 0
            or not 0 < artifact["size_in_bytes"] <= MAX_ARCHIVE_BYTES
            or origin["id"] != run_id
            or origin["head_sha"] != producer
            or origin["head_branch"] != "main"
        ):
            continue
        steps = {step["name"]: step["conclusion"] for step in job["steps"]}
        if (
            job["run_id"] == run_id
            and job["head_sha"] == producer
            and job["status"] == "completed"
            and job["conclusion"] == "success"
            and steps.get("Retain the revision-bound release slices") == "success"
        ):
            return producer, artifact
    raise ValueError("No equivalent release slices from a successful main Apple job")


def restore_archive(raw, destination, producer, artifact, checkout, sdk):
    if len(raw) != artifact["size_in_bytes"] or len(raw) > MAX_ARCHIVE_BYTES:
        raise ValueError("Unexpected release artifact size")
    if f"sha256:{hashlib.sha256(raw).hexdigest()}" != artifact.get("digest"):
        raise ValueError("Unexpected release artifact digest")
    expected = {apple_slices.BUILD_RECEIPT} | {
        f"{target}/{file}"
        for target in apple_slices.TARGETS
        for file in ("manifest.json", "libsuwop_ffi.a")
    }
    if destination.exists() or destination.is_symlink():
        raise ValueError("Release slice destination already exists")
    destination.parent.mkdir(exist_ok=True)
    with ZipFile(io.BytesIO(raw)) as archive:
        members = [entry for entry in archive.infolist() if not entry.is_dir()]
        if len(members) != len(expected) or {entry.filename for entry in members} != expected:
            raise ValueError("Unexpected release artifact files")
        if sum(entry.file_size for entry in members) > MAX_UNPACKED_BYTES:
            raise ValueError("Release artifact is too large to unpack")
        with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
            unpacked = Path(temporary) / "slices"
            for name in sorted(expected):
                path = unpacked / name
                path.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(name) as source, path.open("wb") as output:
                    shutil.copyfileobj(source, output)
            apple_slices.verify_equivalent(unpacked, checkout, producer, sdk)
            unpacked.rename(destination)


def main():
    checkout = apple_slices.revision()
    repository = os.environ["GITHUB_REPOSITORY"]
    current_run = int(os.environ["GITHUB_RUN_ID"])
    sdk = os.environ["SUWOP_APPLE_SDK_IDENTITY"]
    (key,) = sys.argv[1:]
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", repository) or not re.fullmatch(r"[0-9a-f]{64}", key):
        raise ValueError("Invalid release artifact lookup context")
    producer, artifact = matching_artifact(repository, key, current_run)
    raw = api(f"repos/{repository}/actions/artifacts/{artifact['id']}/zip", binary=True, timeout=25)
    restore_archive(raw, Path("Generated/RustSlices"), producer, artifact, checkout, sdk)
    print(producer)


if __name__ == "__main__":
    try:
        main()
    except (
        ValueError,
        OSError,
        KeyError,
        TypeError,
        BadZipFile,
        subprocess.SubprocessError,
    ) as error:
        sys.exit(str(error))
