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
SHARD_COUNTS = Path("VRT/flow-shards.json")


def key_outputs(head, base):
    head_app = content_id(head, APP)
    app = content_id(base, APP) if base else head_app
    runner = content_id(head, RUNNER)
    return {"key": f"flowreview-base-v2-{app}-{runner}", "app-changed": json.dumps(app != head_app)}


def plan_base(app_changed, cache_hit, counts, traces):
    if not app_changed:
        return []

    matrix = shard_matrix(counts)
    if not cache_hit:
        return matrix

    revision = None
    for profile in counts:
        try:
            trace = json.loads((traces / profile / "trace.json").read_text())
            app_sha = trace["provenance"]["app_sha"]
        except (OSError, ValueError, TypeError, KeyError):
            return matrix
        if not isinstance(app_sha, str) or not app_sha.strip():
            return matrix
        if revision is not None and app_sha != revision:
            return matrix
        revision = app_sha

    return []


def shard_counts(path):
    counts = json.loads(path.read_text())
    if not isinstance(counts, dict) or not counts:
        raise ValueError(f"{path} must contain Flow profile shard counts")
    for profile, count in counts.items():
        if not re.fullmatch(r"[a-z0-9-]+", profile) or type(count) is not int or count < 1:
            raise ValueError(f"{path}: invalid shard count for profile {profile}")
    return counts


def shard_matrix(counts):
    return [
        {"profile": profile, "shard": shard, "count": count}
        for profile, count in counts.items()
        for shard in range(1, count + 1)
    ]


def verify_head(counts, jobs):
    conclusions = {
        job["name"]: job["conclusion"]
        for page in json.loads(jobs.read_text())
        for job in page["jobs"]
    }
    problems = []
    for lane in shard_matrix(counts):
        name = "Flow {profile} {shard}/{count}".format(**lane)
        conclusion = conclusions.get(name, "missing")
        if conclusion != "success":
            problems.append(f"{name}: {conclusion or 'incomplete'}")
    if problems:
        raise ValueError(", ".join(problems))


def missing_traces(profiles, traces):
    return [profile for profile in profiles if not (traces / profile / "trace.json").is_file()]


def add_summary(message):
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as summary:
        print(message, file=summary)


def report_head(counts, traces):
    if missing := missing_traces(counts, traces):
        add_summary(f"Missing head traces: {', '.join(missing)}.")


def merge_traces(counts, shards, traces, artifact_prefix, verify):
    sources = {
        profile: [shards / f"{artifact_prefix}-{profile}-{shard}" for shard in range(1, count + 1)]
        for profile, count in counts.items()
    }
    expected = {source for profile_sources in sources.values() for source in profile_sources}
    try:
        downloaded = set(shards.iterdir())
    except FileNotFoundError:
        downloaded = set()
    missing = sorted(
        source.name for source in expected if not source.is_dir() or source.is_symlink()
    )
    extra = sorted(source.name for source in downloaded - expected)
    if missing or extra:
        raise SystemExit(f"Flow shard artifacts: missing {missing}, unexpected {extra}")

    failures = []
    for profile, profile_sources in sources.items():
        destination = str(traces / profile)
        merged = subprocess.run(  # noqa: S603
            [*FLOWREVIEW, "merge", FLOWS, profile, destination, *map(str, profile_sources)],
            check=False,
        )
        if merged.returncode != 0:
            failures.append(f"{profile} (merge)")
        elif verify:
            verified = subprocess.run(  # noqa: S603
                [*FLOWREVIEW, "verify", FLOWS, "--trace", destination], check=False
            )
            if verified.returncode != 0:
                failures.append(f"{profile} (verify)")
    if failures:
        raise SystemExit(f"Flow traces failed: {', '.join(failures)}")


def verify_settled(counts, traces):
    if missing := missing_traces(counts, traces):
        raise SystemExit(f"Missing base traces: {', '.join(missing)}")
    unsettled = []
    for profile in counts:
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
    plan.add_argument("traces", type=Path)
    subparsers.add_parser("matrix")
    merge = subparsers.add_parser("merge")
    merge.add_argument("shards", type=Path)
    merge.add_argument("traces", type=Path)
    merge.add_argument("--artifact-prefix", required=True)
    merge.add_argument("--verify", action="store_true")
    review = subparsers.add_parser("review")
    review.add_argument("artifact", type=Path)
    review.add_argument("captured", type=Path)
    verified = subparsers.add_parser("verify-head")
    verified.add_argument("jobs", type=Path)
    for command in ("report-head", "verify-settled"):
        traces = subparsers.add_parser(command)
        traces.add_argument("traces", type=Path)
    args = parser.parse_args()

    if args.command == "review":
        review_traces(args.artifact, args.captured)
        return

    if args.command != "key":
        counts = shard_counts(SHARD_COUNTS)

    if args.command == "verify-head":
        try:
            verify_head(counts, args.jobs)
        except (OSError, ValueError, TypeError, KeyError) as error:
            raise SystemExit(f"Flow head jobs: {error}") from error
        return

    if args.command == "report-head":
        report_head(counts, args.traces)
        return

    if args.command == "merge":
        merge_traces(counts, args.shards, args.traces, args.artifact_prefix, args.verify)
        return

    if args.command == "key":
        outputs = key_outputs(args.head, args.base)
    elif args.command == "matrix":
        outputs = {"shards": json.dumps(shard_matrix(counts))}
    elif args.command == "verify-settled":
        outputs = {"settled": json.dumps(verify_settled(counts, args.traces))}
    else:
        app_changed = os.environ["APP_CHANGED"] == "true"
        cache_hit = os.environ["CACHE_HIT"] == "true"
        missing = plan_base(app_changed, cache_hit, counts, args.traces)
        outputs = {"missing": json.dumps(missing)}
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as out:
        for key, value in outputs.items():
            print(f"{key}={value}", file=out)


if __name__ == "__main__":
    main()
