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


def key_outputs(head, base):
    head_app = content_id(head, APP)
    app = content_id(base, APP) if base else head_app
    runner = content_id(head, RUNNER)
    return {"key": f"flowreview-base-v2-{app}-{runner}", "app-changed": json.dumps(app != head_app)}


def plan_base(app_changed, cache_hit, workflow, traces):
    if not app_changed:
        return []

    profiles = head_matrix_profiles(workflow)
    if not cache_hit:
        return profiles

    revision = None
    for profile in profiles:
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


def verify_head(workflow, jobs):
    conclusions = {
        job["name"]: job["conclusion"]
        for page in json.loads(jobs.read_text())
        for job in page["jobs"]
    }
    problems = []
    for profile in head_matrix_profiles(workflow):
        conclusion = conclusions.get(f"Flow {profile}", "missing")
        if conclusion != "success":
            problems.append(f"{profile}: {conclusion or 'incomplete'}")
    if problems:
        raise ValueError(", ".join(problems))


def missing_traces(profiles, traces):
    return [profile for profile in profiles if not (traces / profile / "trace.json").is_file()]


def add_summary(message):
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as summary:
        print(message, file=summary)


def report_head(workflow, traces):
    if missing := missing_traces(head_matrix_profiles(workflow), traces):
        add_summary(f"Missing head traces: {', '.join(missing)}.")


def verify_settled(workflow, traces):
    profiles = head_matrix_profiles(workflow)
    if missing := missing_traces(profiles, traces):
        raise SystemExit(f"Missing base traces: {', '.join(missing)}")
    unsettled = []
    for profile in profiles:
        result = subprocess.run(  # noqa: S603
            [*FLOWREVIEW, "verify", FLOWS, "--trace", str(traces / profile), "--settled"],
            check=False,
        )
        if result.returncode != 0:
            unsettled.append(profile)
    if unsettled:
        add_summary(
            f"Base cache not saved. Settled verification did not pass for {', '.join(unsettled)}."
        )
    return not unsettled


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
    plan.add_argument("workflow", type=Path)
    plan.add_argument("traces", type=Path)
    review = subparsers.add_parser("review")
    review.add_argument("artifact", type=Path)
    review.add_argument("captured", type=Path)
    verified = subparsers.add_parser("verify-head")
    verified.add_argument("workflow", type=Path)
    verified.add_argument("jobs", type=Path)
    for command in ("report-head", "verify-settled"):
        traces = subparsers.add_parser(command)
        traces.add_argument("workflow", type=Path)
        traces.add_argument("traces", type=Path)
    args = parser.parse_args()

    if args.command == "verify-head":
        try:
            verify_head(args.workflow, args.jobs)
        except (OSError, ValueError, TypeError, KeyError) as error:
            raise SystemExit(f"Flow head jobs: {error}") from error
        return

    if args.command == "report-head":
        report_head(args.workflow, args.traces)
        return

    if args.command == "review":
        review_traces(args.artifact, args.captured)
        return

    if args.command == "key":
        outputs = key_outputs(args.head, args.base)
    elif args.command == "verify-settled":
        outputs = {"settled": json.dumps(verify_settled(args.workflow, args.traces))}
    else:
        app_changed = os.environ["APP_CHANGED"] == "true"
        cache_hit = os.environ["CACHE_HIT"] == "true"
        missing = plan_base(app_changed, cache_hit, args.workflow, args.traces)
        outputs = {"missing": json.dumps(missing)}
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as out:
        for key, value in outputs.items():
            print(f"{key}={value}", file=out)


if __name__ == "__main__":
    main()
