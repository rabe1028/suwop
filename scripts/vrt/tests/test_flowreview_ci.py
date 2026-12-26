import json
import os
import re
import subprocess
import tempfile
from pathlib import Path
from textwrap import dedent
from types import SimpleNamespace
from unittest import TestCase
from unittest.mock import call, patch

from scripts.vrt.flowreview_ci import (
    FLOWREVIEW,
    FLOWS,
    flow_profiles,
    key_outputs,
    main,
    merge_traces,
    plan_base,
    prepare_plans,
    review_pairs,
    review_traces,
    shard_counts,
    shard_matrix,
    use_plan,
)
from scripts.vrt.flowreview_inputs import APP, RUNNER

ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = ROOT / ".github/workflows/ci.yml"
COUNTS = ROOT / "VRT/flow-shards.json"


def job(name):
    _, _, body = WORKFLOW.read_text().partition(f"\n  {name}:\n")
    return re.split(r"(?m)^  [\w-]+:$", body, maxsplit=1)[0]


def jobs():
    text = WORKFLOW.read_text().partition("\njobs:\n")[2]
    return dict(re.findall(r"(?ms)^  ([\w-]+):\n(.*?)(?=^  [\w-]+:|\Z)", text))


class FlowReviewWorkflowTest(TestCase):
    def test_head_matrix_covers_the_flowreview_profiles(self):
        self.assertCountEqual(shard_counts(COUNTS), flow_profiles(ROOT))

    def test_basic_suite_has_one_lane_and_cannot_satisfy_the_full_gate(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "output"
            plans = root / "plans"
            jobs = root / "jobs.json"
            profile = "iphone-default-ja"
            with patch.dict("os.environ", SUWOP_FLOW_MODE="basic", GITHUB_OUTPUT=str(output)):
                run_ci("matrix", "--plans", plans)
                (lane,) = json.loads(output.read_text().removeprefix("shards="))
                self.assertEqual((lane["profile"], lane["shard"], lane["count"]), (profile, 1, 1))
                plan = json.loads((plans / profile / "plan.json").read_text())
                self.assertEqual(plan["profile"]["language"], "ja")
                self.assertEqual(plan["profile"]["text_size"], "L")
                self.assertEqual(sum(1 + len(p["steps"]) for p in plan["paths"]), 59)
                self.assertCountEqual(
                    plan["contexts"],
                    [
                        "apple-trash",
                        "apple-visibility-unhide",
                        "gallery-selection",
                        "immich-pin",
                        "library",
                        "metadata-description",
                        "ordinary-selected",
                        "protected",
                        "semantic",
                    ],
                )
                args = (plans, lane["plan_key"], FLOWS, "", profile, 1, 1, root / "out.json")
                with patch("builtins.print"):
                    run_ci("use-plan", *args)
                jobs.write_text('[{"jobs":[]}]')
                with self.assertRaisesRegex(SystemExit, "missing"):
                    run_ci("verify-head", jobs)
                jobs.write_text(
                    json.dumps(
                        [{"jobs": [{"name": f"Flow {profile} 1/1", "conclusion": "success"}]}]
                    )
                )
                run_ci("verify-head", jobs)
                with self.assertRaises(SystemExit):
                    run_ci("verify-settled", root)
            with self.assertRaisesRegex(SystemExit, "missing"):
                run_ci("verify-head", jobs)
            with self.assertRaisesRegex(SystemExit, "differs"):
                run_ci("use-plan", *args)

    def test_same_mode_reaches_every_head_step_and_only_full_can_be_cached(self):
        for name in ("ios-test-build", "flow-head", "flow-head-merge", "ios-vrt-gate"):
            self.assertIn("SUWOP_FLOW_MODE: ${{ needs.changes.outputs.mode || 'full' }}", job(name))
        self.assertIn("needs.changes.outputs.mode == 'full'", job("flow-base-save"))
        self.assertIn("needs.changes.outputs.compare == 'true'", job("ios-test-build"))
        for name in ("apple-verify", "ios-test-build", "ios-vrt-gate"):
            self.assertIn("needs.changes.outputs.apple != 'false'", job(name))
        self.assertIn("needs.changes.outputs.app != 'false'", job("immich-api"))

    def test_capture_budget_per_revision(self):
        # Both revisions share the matrix. One extra shard can cost two
        # macOS jobs when the base trace cache is cold.
        lanes = len(shard_matrix(shard_counts(COUNTS)))
        self.assertLessEqual(lanes, 4)
        for name in ("flow-head", "flow-base"):
            with self.subTest(name=name):
                timeout = int(re.search(r"(?m)^    timeout-minutes: (\d+)$", job(name))[1])
                self.assertEqual(timeout, 25)
                self.assertLessEqual(lanes * timeout, 100)

    def test_matrix_output_names_every_shard_once(self):
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory) / "counts.json"
            config.write_text('{"ax":1,"default":2}')
            output = Path(directory) / "output"
            with (
                patch("scripts.vrt.flowreview_ci.SHARD_COUNTS", config),
                patch.dict("os.environ", {"GITHUB_OUTPUT": str(output)}),
            ):
                run_ci("matrix")
            self.assertEqual(
                json.loads(output.read_text().removeprefix("shards=")),
                [
                    {"profile": "ax", "shard": 1, "count": 1},
                    {"profile": "default", "shard": 1, "count": 2},
                    {"profile": "default", "shard": 2, "count": 2},
                ],
            )

    def test_invalid_shard_count_cannot_create_an_empty_matrix(self):
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory) / "counts.json"
            config.write_text('{"profile":0}')
            with self.assertRaisesRegex(ValueError, "invalid shard count for profile profile"):
                shard_counts(config)

    def test_precomputed_plan_is_bound_to_flow_inputs_and_shard(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            flows = root / "Flows"
            flows.mkdir()
            profiles = flows / "profiles.yaml"
            profiles.write_text("fixture")
            bundle = root / "bundle"
            output = root / "plan.json"
            plan, first, second = b"{}\n", b'["p01"]\n', b'["p02"]\n'
            with (
                patch("scripts.vrt.flowreview_ci.FLOWS", flows),
                patch("scripts.vrt.flowreview_ci.fingerprint", return_value="checkout"),
                patch(
                    "scripts.vrt.flowreview_ci.flowreview_output", side_effect=(plan, first, second)
                ) as run,
                patch("builtins.print") as print_result,
            ):
                rows = prepare_plans({"phone": 2}, bundle)
                self.assertEqual(
                    [args.args[0] for args in run.call_args_list], ["plan", "shard", "shard"]
                )
                key = rows[0]["plan_key"]
                use_plan(bundle, key, flows, "", "phone", 1, 2, output)
                print_result.assert_called_once_with(first.decode().strip())
                self.assertEqual(output.read_bytes(), plan)
                for shard, count in ((2, 2), (1, 3)):
                    with self.assertRaisesRegex(ValueError, "path selection differs"):
                        use_plan(bundle, key, flows, "", "phone", shard, count, output)
                selected = bundle / "phone" / "shard-1.json"
                selected.write_bytes(second)
                with self.assertRaisesRegex(ValueError, "path selection differs"):
                    use_plan(bundle, key, flows, "", "phone", 1, 2, output)
                selected.write_bytes(first)
                profiles.write_text("changed")
                with self.assertRaisesRegex(ValueError, "expected flows"):
                    use_plan(bundle, key, flows, "", "phone", 1, 2, output)

    def test_base_rust_cache_matches_ios_test_build(self):
        build, base = job("ios-test-build"), job("flow-base-build")
        for setting, pattern in (
            ("CARGO_INCREMENTAL", r"(?m)^      CARGO_INCREMENTAL: (.+)$"),
            ("CARGO_PROFILE_DEV_DEBUG", r"(?m)^      CARGO_PROFILE_DEV_DEBUG: (.+)$"),
            ("rust-cache-key", r"(?m)^          rust-cache-key: (.+)$"),
            ("apple-compiler-cache", r"(?m)^          apple-compiler-cache: (.+)$"),
        ):
            with self.subTest(setting=setting):
                build_value = re.search(pattern, build)
                base_value = re.search(pattern, base)
                self.assertIsNotNone(build_value)
                self.assertIsNotNone(base_value)
                self.assertEqual(build_value[1], base_value[1])

    def test_base_build_and_shards_run_only_for_missing_shards(self):
        build, shard = job("flow-base-build"), job("flow-base")
        missing = "needs.flow-base-plan.outputs.missing"
        has_missing = f"{missing} != '' && {missing} != '[]'"
        self.assertIn("    name: Flow base build\n", build)
        self.assertIn("    needs: flow-base-plan\n", build)
        self.assertIn(f"    if: {has_missing}\n", build)
        self.assertIn("    needs: [flow-base-plan, flow-base-build, ios-test-build]\n", shard)
        self.assertIn(
            "    if: >-\n"
            "      !cancelled() && needs.flow-base-build.result == 'success' &&\n"
            "      needs.flow-base-build.outputs.simulator-artifact-id != '' &&\n"
            "      needs.ios-test-build.result == 'success' &&\n"
            f"      {has_missing}\n",
            shard,
        )
        self.assertIn("    timeout-minutes: 15\n", build)
        for body in (build, shard):
            self.assertIn("    continue-on-error: true\n", body)
            self.assertIn("ref: ${{ needs.flow-base-plan.outputs.base-sha }}", body)
        self.assertNotIn("flow-base", job("ios-vrt-gate"))

    def test_base_plan_requires_explicit_same_repository_comparison(self):
        self.assertIn(
            "    if: >-\n"
            "      !cancelled() && github.event_name == 'pull_request' &&\n"
            "      github.event.pull_request.head.repo.full_name == github.repository &&\n"
            "      needs.changes.outputs.compare == 'true'\n",
            job("flow-base-plan"),
        )

    def test_base_shards_download_and_unpack_the_base_build_artifact(self):
        build, shard = job("flow-base-build"), job("flow-base")
        self.assertIn("run: exec bash scripts/vrt/flowreview-base.sh base", build)
        self.assertIn(
            'tar --options gzip:compression-level=1 -czf "$RUNNER_TEMP/simulator-products.tgz"'
            " -C base/DerivedData/SimulatorProducts/current .",
            build,
        )
        self.assertIn(
            "name: flow-base-simulator-products-${{ github.run_id }}-${{ github.run_attempt }}",
            build,
        )
        self.assertIn(
            "simulator-artifact-id: ${{ steps.retain-products.outputs.artifact-id }}", build
        )
        self.assertIn("id: retain-products\n", build)
        self.assertRegex(
            shard,
            r"uses: actions/download-artifact@[0-9a-f]{40}[^\n]*\n"
            r"        with:\n"
            r"          artifact-ids: \$\{\{ needs\.flow-base-build\.outputs"
            r"\.simulator-artifact-id }}",
        )
        self.assertIn(
            "SUWOP_SIMULATOR_PRODUCTS: ${{ github.workspace }}/DerivedData/SimulatorProducts/ci",
            shard,
        )
        self.assertIn(
            'tar -xzf "$RUNNER_TEMP/simulator-products.tgz" -C "$SUWOP_SIMULATOR_PRODUCTS"', shard
        )
        self.assertIn(
            "bash scripts/vrt/flowreview-capture.sh DerivedData/FlowBase VRT/Flows", shard
        )
        for build_tool in ("rust-cache-key", "apple-compiler-cache", "xcodegen"):
            self.assertNotIn(build_tool, shard)

    def test_base_build_artifacts_expire_with_the_review_inputs(self):
        def retention(job_name, after):
            body = job(job_name).split(after, 1)[1]
            return re.search(r"retention-days: (\d+)", body)[1]

        review_inputs = {
            retention("flow-head-merge", "name: flow-head\n"),
            retention("flow-base-plan", "name: flow-base-restored\n"),
            retention("flow-base", "name: flow-base-capture-"),
            retention("flow-review", "name: flow-review\n"),
            retention("flow-review", "name: flow-review-pages\n"),
        }
        self.assertEqual(len(review_inputs), 1)
        self.assertEqual(retention("flow-base-build", "id: retain-products\n"), *review_inputs)
        self.assertEqual(retention("ios-test-build", "id: retain-flow-plans\n"), *review_inputs)

    def test_only_the_publish_job_may_write_pull_requests_and_runs_no_checkout(self):
        writable = [name for name, body in jobs().items() if "pull-requests: write" in body]
        self.assertEqual(writable, ["flow-review-publish"])
        publish = jobs()["flow-review-publish"]
        self.assertNotIn("actions/checkout", publish)
        self.assertIn("actions: read", publish)

    def test_publish_script_publishes_every_page_and_survives_one_failure(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        pages = root / "flow-review-pages"
        pages.mkdir()
        calls = root / "gh-calls"
        summary = root / "summary"
        binary = root / "bin"
        binary.mkdir()
        gh = binary / "gh"
        gh.write_text(
            "#!/bin/sh\n"
            'printf \'%s\\n\' "$*" >> "$GH_CALLS"\n'
            'case "$*" in\n'
            '  api*) echo "$CURRENT_BASE" ;;\n'
            "  *list*) echo '- [Flow review phone](https://example.test/artifacts/4)' ;;\n"
            "  *broken.html*) exit 1 ;;\n"
            "esac\n"
        )
        gh.chmod(0o755)

        def publish(current_base="main"):
            body = job("flow-review-publish")
            script = re.search(r"(?ms)^        run: \|\n((?:          .+\n?)+)", body)[1]
            env = {
                **os.environ,
                "PATH": f"{binary}:{os.environ['PATH']}",
                "GH_CALLS": str(calls),
                "GITHUB_STEP_SUMMARY": str(summary),
                "RUNNER_TEMP": str(root),
                "PR": "7",
                "REPO": "rabe1028/suwop",
                "HEAD_SHA": "abc123",
                "REVIEWED_BASE": "main",
                "CURRENT_BASE": current_base,
            }
            return subprocess.run(  # noqa: S603
                ["/bin/bash", "-c", dedent(script)],
                capture_output=True,
                text=True,
                env=env,
                timeout=10,
            )

        for name in ("phone", "mac"):
            (pages / f"{name}.html").write_text("page")
        result = publish()
        self.assertEqual(result.returncode, 0, result.stderr)
        publishes = [call for call in calls.read_text().splitlines() if "publish" in call]
        self.assertEqual(len(publishes), 2)
        for profile in ("phone", "mac"):
            call = next(call for call in publishes if f"#Flow review {profile}" in call)
            self.assertIn("--commit abc123", call)
        self.assertIn("(https://example.test/artifacts/4)", summary.read_text())
        self.assertIn("list 7 -R rabe1028/suwop --commit abc123", calls.read_text())

        calls.write_text("")
        summary.write_text("")
        for name in ("phone", "broken", "mac"):
            (pages / f"{name}.html").write_text("page")
        result = publish()
        self.assertEqual(result.returncode, 1)
        publishes = [call for call in calls.read_text().splitlines() if "publish" in call]
        self.assertEqual(len(publishes), 3)
        self.assertIn("::warning::", result.stdout)
        self.assertIn("broken", result.stdout)
        self.assertIn("(https://example.test/artifacts/4)", summary.read_text())

        calls.write_text("")
        result = publish(current_base="release")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("now targets release", result.stdout)
        self.assertNotIn("publish", calls.read_text())

    def test_review_survives_a_base_build_that_uploaded_no_shards(self):
        review = job("flow-review")
        self.assertIn(
            "      - name: Download newly captured base traces\n"
            "        if: needs.flow-base-plan.outputs.missing != '[]'\n"
            "        continue-on-error: true\n",
            review,
        )

    def test_base_products_download_failure_explains_which_job_to_rerun(self):
        shard = job("flow-base")
        self.assertIn("id: download-base-products\n        continue-on-error: true\n", shard)
        recovery = re.search(
            r"(?m)^      - name: Require the base simulator products\n"
            r"        if: \$\{\{ !cancelled\(\) && "
            r"steps\.download-base-products\.outcome == 'failure' }}\n"
            r"        run: \|\n((?:          .+\n)+)"
            r"      - name: Unpack base simulator test products",
            shard,
        )
        self.assertIsNotNone(recovery)
        result = subprocess.run(  # noqa: S603
            ["/bin/bash", "-c", dedent(recovery[1])],
            capture_output=True,
            text=True,
            timeout=10,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("::error::", result.stdout)
        self.assertIn("Re-run Flow base build and its dependents", result.stdout)

    def test_base_plans_download_failure_explains_which_jobs_to_rerun(self):
        shard = job("flow-base")
        self.assertIn("id: download-flow-plans\n        continue-on-error: true\n", shard)
        recovery = re.search(
            r"(?m)^      - name: Require the head build's Flow plans\n"
            r"        if: \$\{\{ !cancelled\(\) && "
            r"steps\.download-flow-plans\.outcome == 'failure' }}\n"
            r"        run: \|\n((?:          .+\n)+)"
            r"      - name: Capture base from the test build",
            shard,
        )
        self.assertIsNotNone(recovery)
        result = subprocess.run(  # noqa: S603
            ["/bin/bash", "-c", dedent(recovery[1])],
            capture_output=True,
            text=True,
            timeout=10,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("::error::", result.stdout)
        self.assertIn("or all jobs once the run is 14 days old", result.stdout)

    def test_base_shard_matrix_and_plans_both_come_from_ios_test_build(self):
        build, shard = job("ios-test-build"), job("flow-base")
        self.assertIn("flow-shards: ${{ steps.flow-matrix.outputs.shards }}", build)
        self.assertIn(
            "flow-plans-artifact-id: ${{ steps.retain-flow-plans.outputs.artifact-id }}", build
        )
        self.assertIn("id: retain-flow-plans\n", build)
        self.assertIn("--plans DerivedData/SimulatorProducts/current/flow-plans", build)
        self.assertIn("path: DerivedData/SimulatorProducts/current/flow-plans/\n", build)
        self.assertRegex(
            build,
            r"path: DerivedData/SimulatorProducts/current/flow-plans/\n"
            r"          if-no-files-found: error\n          retention-days: 14",
        )
        self.assertIn("include: ${{ fromJSON(needs.ios-test-build.outputs.flow-shards) }}", shard)
        self.assertIn(
            "artifact-ids: ${{ needs.ios-test-build.outputs.flow-plans-artifact-id }}", shard
        )
        self.assertIn("path: ${{ env.SUWOP_FLOWREVIEW_PLANS }}", shard)
        self.assertIn("SUWOP_FLOWREVIEW_PLAN_KEY: ${{ matrix.plan_key }}", shard)
        self.assertIn('"${SUWOP_FLOWREVIEW_PLAN_KEY:?Missing precomputed Flow plan key}"', shard)
        self.assertIn("path: DerivedData/FlowBase\n", shard)


class FlowReviewVerifiedTest(TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.jobs = Path(directory.name) / "jobs.json"
        self.head = [
            {"name": f"Flow {profile} {index}/{count}", "conclusion": "success"}
            for profile, count in shard_counts(COUNTS).items()
            for index in range(1, count + 1)
        ]
        self.other = [
            {"name": "Flow base plan", "conclusion": "success"},
            {"name": "Flow base build", "conclusion": "failure"},
            {
                "name": self.head[-1]["name"].replace("Flow ", "Flow base ", 1),
                "conclusion": "success",
            },
            {"name": "Flow head merge", "conclusion": "success"},
            {"name": "Flow review", "conclusion": "success"},
        ]

    def verify(self, *pages):
        self.jobs.write_text(json.dumps([{"jobs": jobs} for jobs in pages]))
        run_ci("verify-head", self.jobs)

    def test_all_head_jobs_succeeded(self):
        self.verify(self.head)

    def test_slurped_pages_include_head_jobs_and_ignore_other_jobs(self):
        self.verify([self.head[0], *self.other], self.head[1:])

    def test_missing_shard_fails_even_if_another_shard_of_the_profile_succeeded(self):
        name = self.head[-1]["name"]
        with self.assertRaisesRegex(SystemExit, f"{name}: missing"):
            self.verify([*self.head[:-1], *self.other])

    def test_non_successful_shard_fails(self):
        name = self.head[-1]["name"]
        for conclusion in ("cancelled", "failure", "skipped"):
            with (
                self.subTest(conclusion=conclusion),
                self.assertRaisesRegex(SystemExit, f"{name}: {conclusion}"),
            ):
                self.verify([*self.head[:-1], {**self.head[-1], "conclusion": conclusion}])


def run_ci(command, *paths):
    with patch("sys.argv", ["flowreview_ci", command, *map(str, paths)]):
        main()


class FlowReviewBaseTest(TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.traces = self.root / "traces"
        self.summary = self.root / "summary"
        self.output = self.root / "output"
        self.counts = shard_counts(COUNTS)
        self.profiles = list(self.counts)
        self.matrix = shard_matrix(self.counts)

    def trace(self, *parts, app_sha="a" * 40):
        trace = self.root.joinpath(*parts, "trace.json")
        trace.parent.mkdir(parents=True, exist_ok=True)
        trace.write_text(json.dumps({"provenance": {"app_sha": app_sha}}))

    def write_full_set(self):
        for profile in self.profiles:
            self.trace("traces", profile)

    def plan(self, app_changed=True, cache_hit=True):
        return plan_base(app_changed, cache_hit, self.counts, self.traces)

    def test_unchanged_app_needs_no_base_even_on_cache_misses(self):
        self.assertEqual(self.plan(app_changed=False, cache_hit=False), [])

    def test_all_restored_from_one_revision_needs_no_base_capture(self):
        self.write_full_set()
        self.assertEqual(self.plan(), [])

    def test_mixed_restored_revisions_need_every_base_capture(self):
        self.write_full_set()
        self.trace("traces", self.profiles[-1], app_sha="b" * 40)
        self.assertEqual(self.plan(), self.matrix)

    def test_incomplete_restore_needs_every_base_capture(self):
        self.write_full_set()
        (self.traces / self.profiles[-1] / "trace.json").unlink()
        self.assertEqual(self.plan(), self.matrix)

    def test_restore_without_an_exact_hit_needs_every_base_capture(self):
        self.write_full_set()
        self.assertEqual(self.plan(cache_hit=False), self.matrix)

    def test_invalid_revision_needs_every_base_capture(self):
        self.write_full_set()
        self.trace("traces", self.profiles[-1], app_sha=None)
        self.assertEqual(self.plan(), self.matrix)

    def test_head_verification_uses_only_successfully_merged_traces(self):
        shards = self.root / "shards"
        for name in (
            "flow-shard-head-second-2",
            "flow-shard-head-first-1",
            "flow-shard-head-second-1",
        ):
            (shards / name).mkdir(parents=True)
        with (
            patch("scripts.vrt.flowreview_ci.shard_counts", return_value={"first": 1, "second": 2}),
            patch("scripts.vrt.flowreview_ci.subprocess.run") as run,
        ):
            run.side_effect = [SimpleNamespace(returncode=code) for code in (1, 0, 0, 0)]
            with self.assertRaisesRegex(SystemExit, r"first \(merge\)"):
                run_ci(
                    "merge", shards, self.traces, "--artifact-prefix", "flow-shard-head", "--verify"
                )
        self.assertEqual(
            run.call_args_list,
            [
                call(
                    [
                        *FLOWREVIEW,
                        "merge",
                        FLOWS,
                        "first",
                        str(self.traces / "first"),
                        str(shards / "flow-shard-head-first-1"),
                    ],
                    check=False,
                ),
                call(
                    [
                        *FLOWREVIEW,
                        "merge",
                        FLOWS,
                        "second",
                        str(self.traces / "second"),
                        str(shards / "flow-shard-head-second-1"),
                        str(shards / "flow-shard-head-second-2"),
                    ],
                    check=False,
                ),
                call(
                    [*FLOWREVIEW, "verify", FLOWS, "--trace", str(self.traces / "second")],
                    check=False,
                ),
            ],
        )

    def test_head_merge_fails_if_whole_profile_verification_fails(self):
        shards = self.root / "shards"
        (shards / "flow-shard-head-first-1").mkdir(parents=True)
        with patch("scripts.vrt.flowreview_ci.subprocess.run") as run:
            run.side_effect = [SimpleNamespace(returncode=code) for code in (0, 1)]
            with self.assertRaisesRegex(SystemExit, r"first \(verify\)"):
                merge_traces({"first": 1}, shards, self.traces, "flow-shard-head", verify=True)

    def test_base_merge_leaves_settled_verification_to_the_cache_step(self):
        shards = self.root / "shards"
        (shards / "flow-base-capture-base-1").mkdir(parents=True)
        with patch("scripts.vrt.flowreview_ci.subprocess.run") as run:
            run.return_value.returncode = 0
            merge_traces({"base": 1}, shards, self.traces, "flow-base-capture", verify=False)
        run.assert_called_once_with(
            [
                *FLOWREVIEW,
                "merge",
                FLOWS,
                "base",
                str(self.traces / "base"),
                str(shards / "flow-base-capture-base-1"),
            ],
            check=False,
        )

    def test_merge_rejects_a_missing_shard_artifact(self):
        shards = self.root / "shards"
        (shards / "flow-shard-head-phone-1").mkdir(parents=True)
        with (
            patch(
                "scripts.vrt.flowreview_ci.subprocess.run",
                return_value=SimpleNamespace(returncode=0),
            ) as run,
            self.assertRaisesRegex(SystemExit, r"missing \['flow-shard-head-phone-2'\]"),
        ):
            merge_traces({"phone": 2}, shards, self.traces, "flow-shard-head", verify=True)
        run.assert_not_called()

    def test_merge_rejects_an_extra_shard_artifact(self):
        shards = self.root / "shards"
        for name in ("flow-base-capture-phone-1", "flow-base-capture-other-1"):
            (shards / name).mkdir(parents=True)
        with (
            patch(
                "scripts.vrt.flowreview_ci.subprocess.run",
                return_value=SimpleNamespace(returncode=0),
            ) as run,
            self.assertRaisesRegex(SystemExit, r"unexpected \['flow-base-capture-other-1'\]"),
        ):
            merge_traces({"phone": 1}, shards, self.traces, "flow-base-capture", verify=False)
        run.assert_not_called()

    def test_complete_set_verifies_every_trace_before_allowing_cache_save(self):
        self.write_full_set()
        with patch("scripts.vrt.flowreview_ci.subprocess.run") as verify:
            verify.return_value.returncode = 0
            self.verify_settled()
        self.assertEqual(self.output.read_text(), "settled=true\n")
        self.assertEqual(
            verify.call_args_list,
            [
                call(
                    [
                        *FLOWREVIEW,
                        "verify",
                        FLOWS,
                        "--trace",
                        str(self.traces / profile),
                        "--settled",
                    ],
                    check=False,
                )
                for profile in self.profiles
            ],
        )

    def test_missing_base_trace_fails_without_allowing_cache_save(self):
        self.write_full_set()
        profile = self.profiles[-1]
        (self.traces / profile / "trace.json").unlink()
        with (
            patch("scripts.vrt.flowreview_ci.subprocess.run"),
            self.assertRaisesRegex(SystemExit, f"Missing base traces: {profile}"),
        ):
            self.verify_settled()
        self.assertFalse(self.output.exists())

    def test_unsettled_base_is_not_an_error_but_prevents_cache_save(self):
        self.write_full_set()
        with patch("scripts.vrt.flowreview_ci.subprocess.run") as verify:
            verify.side_effect = [
                SimpleNamespace(returncode=int(index == 0)) for index in range(len(self.profiles))
            ]
            self.verify_settled()
        self.assertEqual(verify.call_count, len(self.profiles))
        self.assertEqual(self.output.read_text(), "settled=false\n")
        self.assertIn(self.profiles[0], self.summary.read_text())

    def verify_settled(self):
        env = {"GITHUB_STEP_SUMMARY": str(self.summary), "GITHUB_OUTPUT": str(self.output)}
        with patch.dict("os.environ", env):
            run_ci("verify-settled", self.traces)

    def test_summary_lists_every_profile_without_a_head_trace(self):
        present = self.profiles[0]
        missing = self.profiles[1:]
        self.trace("traces", present)
        (self.traces / missing[0]).mkdir()
        self.summary.write_text("Review status\n")
        with patch.dict("os.environ", {"GITHUB_STEP_SUMMARY": str(self.summary)}):
            run_ci("report-head", self.traces)
        self.assertEqual(
            self.summary.read_text(), f"Review status\nMissing head traces: {', '.join(missing)}.\n"
        )

    def test_cache_keys_use_base_app_and_head_runner(self):
        head, base = self.root / "head", self.root / "base"
        digests = {(head, APP): "head-app", (base, APP): "base-app", (head, RUNNER): "runner"}

        def digest(root, paths):
            return digests[root, paths]

        with patch("scripts.vrt.flowreview_ci.content_id", side_effect=digest):
            self.assertEqual(key_outputs(head, None)["key"], "flowreview-base-v2-head-app-runner")
            key = "flowreview-base-v2-base-app-runner"
            self.assertEqual(key_outputs(head, base), {"key": key, "app-changed": "true"})
            digests[head, APP] = digests[base, APP]
            self.assertEqual(key_outputs(head, base), {"key": key, "app-changed": "false"})

    def test_review_pairs_cached_and_captured_bases_and_lists_incomplete_profiles(self):
        self.trace("artifact", "base", "alpha")
        self.trace("artifact", "head", "alpha")
        self.trace("artifact", "head", "beta")
        self.trace("captured", "beta")
        self.trace("captured", "gamma")
        artifact = self.root / "artifact"
        pairs, missing = review_pairs(["alpha", "beta", "gamma"], artifact, self.root / "captured")
        self.assertEqual(missing, ["gamma"])
        self.assertEqual(
            pairs,
            [
                "--base",
                str(artifact / "base/alpha"),
                "--head",
                str(artifact / "head/alpha"),
                "--base",
                str(artifact / "base/beta"),
                "--head",
                str(artifact / "head/beta"),
            ],
        )
        self.assertTrue((artifact / "base/beta/trace.json").is_file())

    def test_review_passes_the_pages_directory(self):
        artifact = self.root / "artifact"
        pages = self.root / "pages"
        self.trace("artifact", "base", "alpha")
        self.trace("artifact", "head", "alpha")
        with (
            patch("scripts.vrt.flowreview_ci.flow_profiles", return_value=["alpha"]),
            patch("scripts.vrt.flowreview_ci.subprocess.run") as run,
        ):
            review_traces(artifact, self.root / "captured", pages)
        run.assert_called_once_with(
            [
                *FLOWREVIEW,
                "review",
                FLOWS,
                "--base",
                str(artifact / "base/alpha"),
                "--head",
                str(artifact / "head/alpha"),
                "--out",
                str(artifact / "review"),
                "--pages",
                str(pages),
            ],
            check=True,
        )
