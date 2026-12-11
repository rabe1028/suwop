import json
import re
import tempfile
from pathlib import Path
from unittest import TestCase
from unittest.mock import patch

from scripts.vrt.flowreview_ci import (
    flow_profiles,
    head_matrix_profiles,
    key_outputs,
    main,
    plan_base,
    review_pairs,
)
from scripts.vrt.flowreview_inputs import APP, RUNNER

ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = ROOT / ".github/workflows/ci.yml"


def job(name):
    _, _, body = WORKFLOW.read_text().partition(f"\n  {name}:\n")
    return re.split(r"(?m)^  [\w-]+:$", body, maxsplit=1)[0]


class FlowReviewWorkflowTest(TestCase):
    def test_head_matrix_and_base_restores_cover_the_flowreview_profiles(self):
        profiles = flow_profiles(ROOT)
        self.assertCountEqual(head_matrix_profiles(WORKFLOW), profiles)
        restores = re.findall(r"(?m)^        id: restore-(.+)$", job("flow-base-plan"))
        self.assertCountEqual(restores, profiles)


class FlowReviewVerifiedTest(TestCase):
    sha = "a" * 40

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.markers = Path(directory.name)
        self.profiles = head_matrix_profiles(WORKFLOW)
        for profile in self.profiles:
            self.marker(profile).write_text(f"{profile}\n{self.sha}\n")

    def marker(self, profile):
        return self.markers / f"flow-verified-{profile}"

    def verify(self):
        argv = ["flowreview_ci", "verify-head", str(WORKFLOW), str(self.markers), self.sha]
        with patch("sys.argv", argv):
            main()

    def test_full_set_of_current_sha_markers_passes(self):
        self.verify()

    def test_missing_profile_fails(self):
        profile = self.profiles[0]
        self.marker(profile).unlink()
        with self.assertRaisesRegex(SystemExit, f"missing profiles: {profile}"):
            self.verify()

    def test_extra_profile_fails(self):
        self.marker("unexpected").write_text(f"unexpected\n{self.sha}\n")
        with self.assertRaisesRegex(SystemExit, "unexpected profiles: unexpected"):
            self.verify()

    def test_marker_from_another_sha_fails(self):
        profile = self.profiles[0]
        self.marker(profile).write_text(f"{profile}\n{'b' * 40}\n")
        with self.assertRaisesRegex(SystemExit, f"{profile} does not name"):
            self.verify()

    def test_marker_naming_another_profile_fails(self):
        profile = self.profiles[0]
        self.marker(profile).write_text(f"unexpected\n{self.sha}\n")
        with self.assertRaisesRegex(SystemExit, f"{profile} does not name"):
            self.verify()


class FlowReviewBaseTest(TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def trace(self, *parts, app_sha="a" * 40):
        trace = self.root.joinpath(*parts, "trace.json")
        trace.parent.mkdir(parents=True, exist_ok=True)
        trace.write_text(json.dumps({"provenance": {"app_sha": app_sha}}))

    def plan(self, app_changed, *restores):
        steps = {f"restore-{profile}": {"outputs": {"cache-hit": hit}} for profile, hit in restores}
        return plan_base(app_changed, steps, self.root / "traces", self.root / "restored")

    def test_unchanged_app_needs_no_base_even_on_cache_misses(self):
        self.assertEqual(self.plan(False, ("alpha", ""), ("beta", "")), [])
        self.assertFalse((self.root / "restored").exists())

    def test_all_restored_from_one_revision_needs_no_base_capture(self):
        self.trace("traces", "alpha")
        self.trace("traces", "beta")
        self.assertEqual(self.plan(True, ("alpha", "true"), ("beta", "true")), [])
        self.assertTrue((self.root / "restored/alpha/trace.json").is_file())
        self.assertTrue((self.root / "restored/beta/trace.json").is_file())

    def test_mixed_restored_revisions_need_every_base_capture(self):
        self.trace("traces", "alpha")
        self.trace("traces", "beta", app_sha="b" * 40)
        self.assertEqual(self.plan(True, ("alpha", "true"), ("beta", "true")), ["alpha", "beta"])
        self.assertFalse((self.root / "restored").exists())

    def test_one_cache_miss_needs_every_base_capture(self):
        self.trace("traces", "alpha")
        self.assertEqual(self.plan(True, ("alpha", "true"), ("beta", "")), ["alpha", "beta"])
        self.assertFalse((self.root / "restored").exists())

    def test_unusable_cache_hit_needs_every_base_capture(self):
        self.trace("traces", "alpha")
        self.trace("traces", "nonexact")
        self.trace("traces", "invalid", app_sha=None)
        for profile, hit in (("nonexact", "false"), ("incomplete", "true"), ("invalid", "true")):
            with self.subTest(profile=profile):
                self.assertCountEqual(
                    self.plan(True, ("alpha", "true"), (profile, hit)), ["alpha", profile]
                )
                self.assertFalse((self.root / "restored").exists())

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
