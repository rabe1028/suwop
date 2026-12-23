import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from scripts.lib.verify import fingerprint
from scripts.vrt import basic_flows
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


def plan_source(flows):
    yaml_files = sorted(path for path in flows.iterdir() if path.suffix == ".yaml")
    return fingerprint(Path.cwd()), [(path.name, digest(path.read_bytes())) for path in yaml_files]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def plan_key(source, profile, shard, count, plan, paths):
    return digest(json.dumps([source, profile, shard, count, digest(plan), digest(paths)]).encode())


def prepare_plans(counts, output, *, suite=None):
    suite = suite or FLOWS
    source = plan_source(Path(suite))
    plans = {}
    for profile in counts:
        folder = output / profile
        folder.mkdir(parents=True)
        plan = flowreview_output("plan", suite, "--profile", profile)
        (folder / "plan.json").write_bytes(plan)
        plans[profile] = plan
    lanes = shard_matrix(counts)
    for lane in lanes:
        profile, shard, count = lane["profile"], lane["shard"], lane["count"]
        folder = output / profile
        paths = flowreview_output("shard", str(folder / "plan.json"), str(shard), str(count))
        (folder / f"shard-{shard}.json").write_bytes(paths)
        lane["plan_key"] = plan_key(source, profile, shard, count, plans[profile], paths)
    return lanes


def use_plan(folder, key, flows, context, profile, shard, count, output, *, suite=None):
    if (
        flows.resolve() != Path(FLOWS).resolve()
        or context
        or not re.fullmatch(r"[a-z0-9-]+", profile)
        or not 1 <= shard <= count
    ):
        raise ValueError("expected repository flows, a whole profile and a valid shard index")
    folder = folder / profile
    plan = (folder / "plan.json").read_bytes()
    paths = (folder / f"shard-{shard}.json").read_bytes()
    if key != plan_key(plan_source(suite or flows), profile, shard, count, plan, paths):
        raise ValueError("plan or path selection differs from the expected flows, profile or shard")
    output.write_bytes(plan)
    print(paths.decode().rstrip())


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


def merge_traces(counts, shards, traces, artifact_prefix, verify, *, suite=FLOWS):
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
            [*FLOWREVIEW, "merge", suite, profile, destination, *map(str, profile_sources)],
            check=False,
        )
        if merged.returncode != 0:
            failures.append(f"{profile} (merge)")
        elif verify:
            verified = subprocess.run(  # noqa: S603
                [*FLOWREVIEW, "verify", suite, "--trace", destination], check=False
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


def flowreview_output(*args, cwd=None):
    return subprocess.check_output([*FLOWREVIEW, *args], cwd=cwd)  # noqa: S603


def flow_profiles(cwd=None):
    return flowreview_output("profiles", FLOWS, cwd=cwd).decode().splitlines()


def review_traces(artifact, captured, pages):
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
        [
            *FLOWREVIEW,
            "review",
            FLOWS,
            *pairs,
            "--out",
            str(artifact / "review"),
            "--pages",
            str(pages),
        ],
        check=True,
    )


def main():
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command", required=True)
    key = subparsers.add_parser("key")
    key.add_argument("head", type=Path)
    key.add_argument("base", type=Path, nargs="?")
    plan = subparsers.add_parser("plan")
    plan.add_argument("traces", type=Path)
    matrix = subparsers.add_parser("matrix")
    matrix.add_argument("--plans", type=Path)
    prepared = subparsers.add_parser("use-plan")
    prepared.add_argument("folder", type=Path)
    prepared.add_argument("key")
    prepared.add_argument("flows", type=Path)
    prepared.add_argument("context")
    prepared.add_argument("profile")
    prepared.add_argument("shard", type=int)
    prepared.add_argument("count", type=int)
    prepared.add_argument("output", type=Path)
    merge = subparsers.add_parser("merge")
    merge.add_argument("shards", type=Path)
    merge.add_argument("traces", type=Path)
    merge.add_argument("--artifact-prefix", required=True)
    merge.add_argument("--verify", action="store_true")
    review = subparsers.add_parser("review")
    review.add_argument("artifact", type=Path)
    review.add_argument("captured", type=Path)
    review.add_argument("pages", type=Path)
    verified = subparsers.add_parser("verify-head")
    verified.add_argument("jobs", type=Path)
    for command in ("report-head", "verify-settled"):
        traces = subparsers.add_parser(command)
        traces.add_argument("traces", type=Path)
    args = parser.parse_args()
    mode = os.environ.get("SUWOP_FLOW_MODE", "full")
    if mode == "full":
        execute(args, FLOWS, None)
    elif mode == "basic" and args.command in {"matrix", "use-plan", "merge", "verify-head"}:
        with tempfile.TemporaryDirectory() as root:
            suite = basic_flows.materialize(Path(FLOWS), Path(root))
            execute(args, suite, {basic_flows.PROFILE: 1})
    else:
        parser.error(f"Invalid Flow mode {mode!r} for {args.command}")


def execute(args, suite, counts):
    if args.command == "use-plan":
        try:
            use_plan(
                args.folder,
                args.key,
                args.flows,
                args.context,
                args.profile,
                args.shard,
                args.count,
                args.output,
                suite=Path(suite),
            )
        except (OSError, ValueError) as error:
            raise SystemExit(f"Flow precomputed plan: {error}") from error
        return

    if args.command == "review":
        review_traces(args.artifact, args.captured, args.pages)
        return

    if args.command != "key" and counts is None:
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
        merge_traces(
            counts, args.shards, args.traces, args.artifact_prefix, args.verify, suite=suite
        )
        return

    if args.command == "key":
        outputs = key_outputs(args.head, args.base)
    elif args.command == "matrix":
        lanes = (
            prepare_plans(counts, args.plans, suite=suite) if args.plans else shard_matrix(counts)
        )
        outputs = {"shards": json.dumps(lanes)}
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
