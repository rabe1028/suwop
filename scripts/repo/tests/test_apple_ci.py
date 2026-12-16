import io
from unittest import TestCase
from unittest.mock import patch

from scripts.repo.apple_ci import main, select


class AppleScopeTest(TestCase):
    def test_full_for_sensitive_or_unknown_paths_and_manual_runs(self):
        for path in (
            "App/PhotoViewer.swift",
            "App/TransferViews.swift",
            "App/CollectionViews.swift",
            "App/ImmichLockedVideoSurface.swift",
            "crates/suwop-core/src/immich_locked/video.rs",
            "crates/suwop-core/src/immich_live_writes/ordinary_images.rs",
            "crates/suwop-core/src/ordinary_selected.rs",
            "crates/suwop-core/src/workflow/apple_scan.rs",
            "App/ProtectedLibrarySession.swift",
            "App/ja.lproj/Messages.strings",
            "Sources/Permissions.swift",
            "crates/core/src/deletion.rs",
            "VRT/Flows/semantic.yaml",
            ".github/workflows/ci.yml",
            "VRT/environment.json",
        ):
            with self.subTest(path=path):
                self.assertEqual(select([path], "pull_request", "", "", ""), "full")
        self.assertEqual(select(["App/HTTPExecutor.swift"], "schedule", "", "", ""), "full")
        self.assertEqual(select([], "pull_request", "", "", ""), "full")
        self.assertEqual(select(["docs/doc.md"], "workflow_dispatch", "", "", ""), "full")

    def test_ordinary_pr_and_explicit_comparison(self):
        for request, mode, compare in (
            ("other", "basic", "false"),
            ("full", "full", "false"),
            ("compare", "full", "true"),
        ):
            with (
                self.subTest(request=request),
                patch.dict(
                    "os.environ",
                    GITHUB_EVENT_NAME="pull_request",
                    GITHUB_SHA="sha",
                    TREE="tree",
                    FLOW_REQUEST=request,
                ),
                patch("sys.stdin", io.StringIO("App/HTTPExecutor.swift\0docs/doc.md\0")),
                patch("sys.stdout", new_callable=io.StringIO) as output,
            ):
                main()
                self.assertEqual(
                    output.getvalue(), f"app=true\nmode={mode}\napple=true\ncompare={compare}\n"
                )

    def test_documentation_and_cache_inputs_do_not_need_api_access(self):
        with patch("scripts.repo.apple_ci.api") as api:
            for event in ("pull_request", "push"):
                self.assertEqual(select(["docs/doc.md"], event, "", "", ""), "skip")
            self.assertEqual(select(["Cargo.lock"], "push", "", "", ""), "full")
            api.assert_not_called()


@patch.dict("os.environ", GITHUB_REPOSITORY="org/repo")
class AppleReuseTest(TestCase):
    def setUp(self):
        repo = {"full_name": "org/repo"}
        self.pr = {
            "merged_at": "today",
            "merge_commit_sha": "main",
            "base": {"ref": "main"},
            "head": {"sha": "tip", "repo": repo},
        }
        self.run = {"id": 123, "head_sha": "tip", "conclusion": "success", "head_repository": repo}
        self.jobs = [
            {"name": name, "conclusion": "success"}
            for name in (
                "Apple verify",
                "iOS test build",
                "VRT gate",
                "Flow head merge (basic tree)",
            )
        ]

    def push(self, path="crates/suwop-core/src/lib.rs", tree="tree"):
        with patch(
            "scripts.repo.apple_ci.api",
            side_effect=[
                [self.pr],
                {"workflow_runs": [self.run]},
                {"jobs": self.jobs, "total_count": 4},
            ],
        ):
            return select([path], "push", "", "main", tree)

    def test_only_the_tested_merge_tree_and_required_suite_can_be_reused(self):
        self.assertEqual(self.push(), "reuse")
        self.assertEqual(self.push(tree="changed"), "full")
        self.assertEqual(self.push("App/GalleryView.swift"), "full")
        self.jobs[-1]["name"] = "Flow head merge (full tree)"
        self.assertEqual(self.push("App/GalleryView.swift"), "reuse")
        self.assertEqual(self.push(), "reuse")

    def test_partial_failed_or_skipped_jobs_never_count(self):
        for job in self.jobs:
            with self.subTest(job=job), patch.dict(job, conclusion="skipped"):
                self.assertEqual(self.push(), "full")
        self.jobs.pop()
        self.assertEqual(self.push(), "full")

    def test_wrong_head_unmerged_or_unsuccessful_run(self):
        for item, changes in (
            (self.pr, {"merge_commit_sha": "another"}),
            (self.pr, {"merged_at": None}),
            (self.pr, {"base": {"ref": "topic"}}),
            (self.run, {"conclusion": "failure"}),
            (self.run, {"head_sha": "stale"}),
            (self.run, {"head_repository": {"full_name": "fork"}}),
        ):
            with self.subTest(changes=changes), patch.dict(item, changes):
                self.assertEqual(self.push(), "full")

    def test_direct_push_and_api_errors_fall_back_to_full(self):
        for response in ([], OSError(), {}):
            with (
                self.subTest(response=response),
                patch("scripts.repo.apple_ci.api", side_effect=[response]),
            ):
                self.assertEqual(select(["Cargo.toml"], "push", "", "main", "tree"), "full")
