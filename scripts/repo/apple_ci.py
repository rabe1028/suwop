"""Select the Apple test suite and prove when a main push can reuse PR checks."""

import json
import os
import re
import subprocess
import sys

from scripts.repo.ci_scope import affects_app, app_independent

# These inputs need a main build to refresh shared compiler caches.
CACHE_INPUTS = {
    "Cargo.lock",
    "Package.swift",
    "Package.resolved",
    "rust-toolchain.toml",
    "mise.toml",
    "mise.lock",
    "VRT/environment.json",
}
FULL_INPUTS = (
    "VRT/",
    "tools/flowreview/",
    "scripts/vrt/",
    "scripts/apple/",
    "NativeAcceptance/",
    ".github/actions/",
    ".github/workflows/ci.yml",
    "scripts/repo/apple_ci.py",
    "scripts/repo/ci_scope.py",
    "project.yml",
    "Resources/",
    "Config/",
)
SENSITIVE = re.compile(
    r"accessibility|dynamic.?type|localiz|layout|permission|authorization|privacy|"
    r"locked|live[_/-]?photo|live[_/-]|ordinary[_/-]selected|apple[_/-]scan|protection|surface\.swift$|"
    r"protected|visibility|delete|deletion|trash|confirmation|\.lproj/|\.xcstrings$|\.strings(dict)?$",
    re.IGNORECASE,
)


def full_required(paths):
    return not paths or any(
        not app_independent(path)
        and (
            path in CACHE_INPUTS
            or path.startswith(FULL_INPUTS)
            or SENSITIVE.search(path)
            or path.endswith(
                (
                    "View.swift",
                    "Views.swift",
                    "Sheet.swift",
                    "Menu.swift",
                    "Picker.swift",
                    "Grid.swift",
                    "Viewer.swift",
                    "Controls.swift",
                    "Section.swift",
                    "Alert.swift",
                )
            )
        )
        for path in paths
    )


def api(endpoint):
    return json.loads(
        subprocess.check_output(  # noqa: S603
            ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{endpoint}"],  # noqa: S607
            timeout=15,
        )
    )


def verified_run(sha, tree, require_full):
    """Only use GitHub's job metadata. Never execute or download a PR artifact on main."""
    repo = os.environ["GITHUB_REPOSITORY"]
    prs = [
        pr
        for pr in api(f"commits/{sha}/pulls")
        if pr["merged_at"]
        and pr["merge_commit_sha"] == sha
        and pr["base"]["ref"] == "main"
        and pr["head"]["repo"]["full_name"] == repo
    ]
    if len(prs) != 1:
        return None
    head = prs[0]["head"]["sha"]
    runs = api(f"actions/workflows/ci.yml/runs?event=pull_request&head_sha={head}&per_page=1")
    if not runs["workflow_runs"]:
        return None
    run = runs["workflow_runs"][0]
    if (
        run["conclusion"] != "success"
        or run["head_sha"] != head
        or run["head_repository"]["full_name"] != repo
    ):
        return None
    jobs = api(f"actions/runs/{run['id']}/jobs?filter=latest&per_page=100")
    if len(jobs["jobs"]) != jobs["total_count"]:
        return None
    passed = {job["name"] for job in jobs["jobs"] if job["conclusion"] == "success"}
    if not {"Apple verify", "iOS test build", "VRT gate"} <= passed:
        return None
    modes = ("full",) if require_full else ("full", "basic")
    if any(f"Flow head merge ({mode} {tree})" in passed for mode in modes):
        return run["id"]
    return None


def select(paths, event, request, sha, tree):
    if event in ("workflow_dispatch", "schedule") or not paths:
        return "full"
    if not affects_app(paths):
        return "skip"
    full = full_required(paths)
    if event == "pull_request":
        return "full" if full or request in {"full", "compare"} else "basic"
    if event == "push" and CACHE_INPUTS.isdisjoint(paths):
        try:
            run = verified_run(sha, tree, full)
        except (subprocess.SubprocessError, OSError, ValueError, TypeError, KeyError) as error:
            print(
                f"Cannot verify PR checks ({type(error).__name__}), running full CI.",
                file=sys.stderr,
            )
        else:
            if run:
                print(
                    f"Reusing successful Apple checks from run {run} for tree {tree}.",
                    file=sys.stderr,
                )
                return "reuse"
    return "full"


def main():
    paths = [path for path in sys.stdin.read().split("\0") if path]
    event = os.environ["GITHUB_EVENT_NAME"]
    request = os.environ.get("FLOW_REQUEST", "")
    mode = select(paths, event, request, os.environ["GITHUB_SHA"], os.environ["TREE"])
    # Apple reuse must never suppress Immich integration checks.
    print(f"app={str(affects_app(paths)).lower()}")
    print(f"mode={mode}")
    print(f"apple={str(mode in ('basic', 'full')).lower()}")
    compare = event == "pull_request" and mode == "full" and request == "compare"
    print(f"compare={str(compare).lower()}")


if __name__ == "__main__":
    main()
