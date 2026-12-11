import subprocess
import sys
from unittest import TestCase

from scripts.repo.ci_scope import affects_app


class CiScopeTest(TestCase):
    def test_tool_flow_pilot_and_doc_changes_skip_the_app_jobs(self):
        self.assertFalse(
            affects_app(
                [
                    "tools/flowreview/src/review/mod.rs",
                    "VRT/Flows/library.yaml",
                    "experiments/video-flow/features/video.feature",
                    ".github/workflows/flow-review.yml",
                    "scripts/vrt/flowreview-capture.sh",
                    "docs/ci-efficiency.md",
                    "docs/flowreview/design.md",
                    "README.md",
                    "AGENTS.md",
                ]
            )
        )

    def test_any_app_input_runs_the_app_jobs(self):
        for path in (
            "App/GalleryView.swift",
            "crates/suwop-core/src/lib.rs",
            "Cargo.lock",
            "Makefile",
            ".github/workflows/ci.yml",
            ".github/actions/setup-ci/action.yml",
            "VRT/UITests/GalleryUITests.swift",
            "VRT/environment.json",
            "scripts/vrt/vrt.py",
            "Tests/fixtures/private_video/README.md",
            "crates/suwop-core/data/README.md",
            "App/Import/README.md",
            "VRT/Host/NOTES.md",
            "tools/other/run.sh",
            "tools/flowreview/runner/FlowReviewRunner.swift",
        ):
            with self.subTest(path=path):
                self.assertTrue(affects_app(["tools/flowreview/README.md", path]))

    def test_an_empty_change_runs_the_app_jobs(self):
        self.assertTrue(affects_app([]))

    def test_prints_the_step_output_for_nul_separated_git_diff_names(self):
        for names, expected in (
            ("tools/flowreview/Cargo.toml\0docs/caf\u00e9 notes.md\0", "app=false\n"),
            ("tools/flowreview/Cargo.toml\0App/caf\u00e9.swift\0", "app=true\n"),
            ("", "app=true\n"),
        ):
            with self.subTest(names=names):
                run = subprocess.run(
                    [sys.executable, "-m", "scripts.repo.ci_scope"],
                    input=names,
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    check=True,
                )
                self.assertEqual(run.stdout, expected)
