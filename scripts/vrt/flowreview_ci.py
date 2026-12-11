import argparse
import json
import os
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


def plan_base(app_changed, steps, traces, artifact):
    if not app_changed:
        return []

    missing = []
    for step_id, step in sorted(steps.items()):
        if not step_id.startswith("restore-"):
            continue
        profile = step_id.removeprefix("restore-")
        trace = traces / profile
        if step.get("outputs", {}).get("cache-hit") == "true" and (trace / "trace.json").is_file():
            artifact.mkdir(exist_ok=True, parents=True)
            shutil.move(trace, artifact / profile)
        else:
            missing.append(profile)
    return missing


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
    args = parser.parse_args()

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
