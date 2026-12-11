import argparse
import json
import os
import re
import shutil
import subprocess
from pathlib import Path

from scripts.vrt.flowreview_inputs import APP, RUNNER, content_id

FLOWREVIEW = (
    "cargo",
    "run",
    "--locked",
    "--quiet",
    "--manifest-path",
    "tools/flowreview/Cargo.toml",
    "--",
)
FLOWS = "VRT/Flows"
VERIFIED_PREFIX = "flow-verified-"


def key_outputs(head, base):
    head_app = content_id(head, APP)
    app = content_id(base, APP) if base else head_app
    runner = content_id(head, RUNNER)
    return {"key": f"flowreview-base-v2-{app}-{runner}", "app-changed": json.dumps(app != head_app)}


def plan_base(app_changed, steps, traces, artifact):
    if not app_changed:
        return []

    profiles = [
        step.removeprefix("restore-") for step in sorted(steps) if step.startswith("restore-")
    ]
    revision = None
    for profile in profiles:
        if steps[f"restore-{profile}"].get("outputs", {}).get("cache-hit") != "true":
            return profiles
        try:
            trace = json.loads((traces / profile / "trace.json").read_text())
            app_sha = trace["provenance"]["app_sha"]
        except (OSError, ValueError, TypeError, KeyError):
            return profiles
        if not isinstance(app_sha, str) or not app_sha.strip():
            return profiles
        if revision is not None and app_sha != revision:
            return profiles
        revision = app_sha

    for profile in profiles:
        artifact.mkdir(exist_ok=True, parents=True)
        shutil.move(traces / profile, artifact / profile)
    return []


def head_matrix_profiles(workflow):
    _, _, rest = workflow.read_text().partition("\n  flow-head:\n")
    job = re.split(r"(?m)^  \S", rest, maxsplit=1)[0]
    job = re.sub(r"(?m)^[ \t]*(?:#[^\n]*)?\n|[ \t]*#[^\n]*$", "", job)
    matrix = re.search(r"(?m)^      matrix:\n        profile:\n((?: {10}[^\n]*\n)+)", job)
    if matrix is None:
        raise ValueError("flow-head must declare a profile matrix")
    profiles = re.findall(r"(?m)^          - ([a-z0-9-]+)$", matrix[1])
    if len(profiles) != len(matrix[1].splitlines()) or len(profiles) != len(set(profiles)):
        raise ValueError("flow-head must declare a list of distinct profile IDs")
    return profiles


def verify_head(workflow, markers, sha):
    expected = set(head_matrix_profiles(workflow))
    found = {
        path.name.removeprefix(VERIFIED_PREFIX) for path in markers.glob(f"{VERIFIED_PREFIX}*")
    }
    if found != expected:
        problems = []
        if missing := expected - found:
            problems.append(f"missing profiles: {', '.join(sorted(missing))}")
        if extra := found - expected:
            problems.append(f"unexpected profiles: {', '.join(sorted(extra))}")
        raise ValueError("; ".join(problems))
    for profile in sorted(expected):
        path = markers / f"{VERIFIED_PREFIX}{profile}"
        if path.read_text().splitlines() != [profile, sha]:
            raise ValueError(f"Marker for {profile} does not name profile {profile} and SHA {sha}")


def review_pairs(profiles, artifact, captured):
    pairs, missing = [], []
    for profile in profiles:
        base = artifact / "base" / profile
        head = artifact / "head" / profile
        source = captured / profile
        if not base.exists() and (source / "trace.json").is_file():
            base.parent.mkdir(exist_ok=True, parents=True)
            shutil.move(source, base)
        if (base / "trace.json").is_file() and (head / "trace.json").is_file():
            pairs.extend(("--base", str(base), "--head", str(head)))
        else:
            missing.append(profile)
    return pairs, missing


def flow_profiles(cwd=None):
    listing = subprocess.check_output(  # noqa: S603
        [*FLOWREVIEW, "profiles", FLOWS], cwd=cwd, text=True
    )
    return listing.splitlines()


def review_traces(artifact, captured):
    pairs, missing = review_pairs(flow_profiles(), artifact, captured)
    if missing:
        print(
            f"::warning::No complete base and head pairs for {', '.join(missing)}. "
            "No review page was generated."
        )
        return
    base_flows = f"base/{FLOWS}"
    if (
        Path(base_flows).is_dir()
        and subprocess.run([*FLOWREVIEW, "check", base_flows], check=False).returncode == 0  # noqa: S603
    ):
        pairs.extend(("--base-flows", base_flows))
    subprocess.run(  # noqa: S603
        [*FLOWREVIEW, "review", FLOWS, *pairs, "--out", str(artifact / "review")], check=True
    )


def main():
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command", required=True)
    key = subparsers.add_parser("key")
    key.add_argument("head", type=Path)
    key.add_argument("base", type=Path, nargs="?")
    plan = subparsers.add_parser("plan")
    plan.add_argument("traces", type=Path)
    plan.add_argument("artifact", type=Path)
    review = subparsers.add_parser("review")
    review.add_argument("artifact", type=Path)
    review.add_argument("captured", type=Path)
    verified = subparsers.add_parser("verify-head")
    verified.add_argument("workflow", type=Path)
    verified.add_argument("markers", type=Path)
    verified.add_argument("sha")
    args = parser.parse_args()

    if args.command == "verify-head":
        try:
            verify_head(args.workflow, args.markers, args.sha)
        except (OSError, ValueError) as error:
            raise SystemExit(f"Flow head verification markers: {error}") from error
        return

    if args.command == "review":
        review_traces(args.artifact, args.captured)
        return

    if args.command == "key":
        outputs = key_outputs(args.head, args.base)
    else:
        app_changed = os.environ["APP_CHANGED"] == "true"
        restore_steps = json.loads(os.environ["RESTORE_STEPS"])
        missing = plan_base(app_changed, restore_steps, args.traces, args.artifact)
        outputs = {"missing": json.dumps(missing)}
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as out:
        for key, value in outputs.items():
            print(f"{key}={value}", file=out)


if __name__ == "__main__":
    main()
