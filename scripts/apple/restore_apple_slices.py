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
from pathlib import Path
from zipfile import BadZipFile, ZipFile

from scripts.apple import apple_slices
from scripts.lib.actions_jobs import carried_job

MAX_ARCHIVE_BYTES = 100 * 1024**2
MAX_UNPACKED_BYTES = 256 * 1024**2
MAX_DISCOVERY_PAGES = 10
RELEASE_ARTIFACT = "apple-release-slices"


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


def candidate_main_runs(lookup, prefix, key, current_run, artifact_prefix):
    # A recent main release often wins in three requests, regardless of how
    # many unrelated artifacts were uploaded afterward. Main itself skips its
    # own run. Check both recent candidates because a reuse-only run may not
    # have published an artifact itself.
    recent = lookup(f"{prefix}/workflows/ci.yml/runs?branch=main&event=push&per_page=2")
    seen = {current_run}
    for run in recent["workflow_runs"]:
        run_id = run["id"]
        if type(run_id) is int and run_id > 0 and run_id not in seen:
            seen.add(run_id)
            yield run, run_id, run["head_sha"]

    # Fall back to pages of artifacts so busy repositories need not query each
    # main run separately. The caller still verifies each candidate's origin.
    names = re.compile(rf"{artifact_prefix}-([0-9a-f]{{40}})-[1-9][0-9]*-{key}")
    for page in range(1, MAX_DISCOVERY_PAGES + 1):
        artifacts = lookup(f"{prefix}/artifacts?per_page=100&page={page}")["artifacts"]
        for artifact in artifacts:
            match = names.fullmatch(artifact["name"])
            if not match or artifact["expired"] is not False:
                continue
            origin = artifact.get("workflow_run") or {}
            run_id = origin.get("id")
            if (
                type(run_id) is int
                and run_id > 0
                and run_id not in seen
                and origin.get("head_branch") == "main"
                and origin.get("head_sha") == match[1]
            ):
                seen.add(run_id)
                yield lookup(f"{prefix}/runs/{run_id}"), run_id, match[1]
        if len(artifacts) < 100:
            return


def matching_artifact(
    repository,
    key,
    current_run,
    *,
    artifact_prefix=RELEASE_ARTIFACT,
    job_name="Apple verify",
    upload_step="Retain the revision-bound release slices",
):
    prefix = f"repos/{repository}/actions"
    deadline = time.monotonic() + 15

    def lookup(endpoint):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise ValueError("Apple compiler artifact lookup timed out")
        return api(endpoint, timeout=min(8, remaining))

    for run, run_id, producer in candidate_main_runs(
        lookup, prefix, key, current_run, artifact_prefix
    ):
        attempt = run["run_attempt"]
        if (
            run["id"] != run_id
            or run["head_sha"] != producer
            or not re.fullmatch(r"[0-9a-f]{40}", producer)
            or run["head_branch"] != "main"
            or run["event"] != "push"
            or run["path"] != ".github/workflows/ci.yml"
            or run["head_repository"]["full_name"] != repository
        ):
            continue
        run_api = f"{prefix}/runs/{run_id}"
        name_pattern = re.compile(f"{artifact_prefix}-{producer}-([1-9][0-9]*)-{key}")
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
            job for job in jobs["jobs"] if job["name"] == job_name and not carried_job(job)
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
        publication = [step for step in job["steps"] if step["name"] == upload_step]
        if (
            job["run_id"] == run_id
            and job["head_sha"] == producer
            and job["status"] == "completed"
            and job["conclusion"] == "success"
            and len(publication) == 1
            and publication[0]["conclusion"] == "success"
        ):
            # Match the named attempt and carry the exact artifact ID to download.
            # Runner step timestamps and artifact-service clocks are independent.
            return producer, artifact
    raise ValueError(
        f"No equivalent {artifact_prefix} inputs from a successful main {job_name} job"
    )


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
