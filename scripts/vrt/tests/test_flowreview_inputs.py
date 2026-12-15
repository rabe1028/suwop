import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from scripts.repo.ci_scope import affects_app
from scripts.vrt.flowreview_inputs import APP, RUNNER, content_id

ROOT = Path(__file__).resolve().parents[3]


def git(checkout, *args):
    return subprocess.run(  # noqa: S603
        [
            "/usr/bin/git",
            "-C",
            checkout,
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.com",
            "-c",
            "commit.gpgsign=false",
            *args,
        ],
        check=True,
        capture_output=True,
        text=True,
    ).stdout


class FlowReviewInputsTest(unittest.TestCase):
    def checkout(self, files):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        for name, text in {".gitignore": "*.local\n", **files}.items():
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(text)
        git(root, "init", "-q")
        git(root, "add", ".")
        git(root, "commit", "-qm", "fixture")
        return root

    def test_names_the_same_inputs_alike_in_any_commit(self):
        inputs = {"App/View.swift": "view", "VRT/Host/Host.swift": "host"}
        first = self.checkout({**inputs, "README.md": "one"})
        second = self.checkout({**inputs, "README.md": "two"})
        git(second, "commit", "-q", "--allow-empty", "-m", "another commit")
        self.assertEqual(content_id(first, APP), content_id(second, APP))
        self.assertNotEqual(content_id(first, APP), content_id(first, RUNNER))

    def test_any_change_to_an_input_changes_the_name(self):
        changes = {
            "tracked edit": lambda root: (root / "App/View.swift").write_text("edited"),
            "untracked file": lambda root: (root / "App/New.swift").write_text("new"),
            "deleted file": lambda root: (root / "VRT/Host/Host.swift").unlink(),
            "input that did not exist": lambda root: (root / "Package.swift").write_text("package"),
            "moved file": lambda root: (root / "App/View.swift").rename(root / "App/Renamed.swift"),
            "nested edit": lambda root: (root / "App/Deep/Nested.swift").write_text("edited"),
            "Makefile edit": lambda root: (root / "Makefile").write_text(
                "simulator-products: edited\n"
            ),
        }
        inputs = {
            "App/View.swift": "view",
            "App/Deep/Nested.swift": "nested",
            "VRT/Host/Host.swift": "host",
            "Makefile": "simulator-products:\n",
        }
        for label, change in changes.items():
            with self.subTest(change=label):
                root = self.checkout(inputs)
                clean = content_id(root, APP)
                change(root)
                self.assertNotEqual(content_id(root, APP), clean)

    def test_same_size_edit_with_identical_git_stat_data_invalidates_cache(self):
        root = self.checkout({"App/Deep/Nested.swift": "nested"})
        git(root, "config", "core.trustctime", "false")
        source = root / "App/Deep/Nested.swift"
        stamp = (1_600_000_000, 1_600_000_000)
        os.utime(source, stamp)
        git(root, "update-index", "--refresh")
        clean = content_id(root, APP)
        source.write_text("edited")
        os.utime(source, stamp)
        self.assertNotEqual(content_id(root, APP), clean)

    def test_files_outside_the_inputs_and_ignored_files_keep_the_name(self):
        root = self.checkout({"App/View.swift": "view", "README.md": "readme"})
        clean = content_id(root, APP)
        (root / "README.md").write_text("edited")
        (root / "docs").mkdir()
        (root / "docs/new.md").write_text("new")
        (root / "App/build.local").write_text("ignored")
        self.assertEqual(content_id(root, APP), clean)

    def test_leaves_the_checkout_index_alone(self):
        root = self.checkout({"App/View.swift": "view"})
        (root / "App/View.swift").write_text("edited")
        (root / "App/New.swift").write_text("new")
        before = git(root, "status", "--porcelain")
        content_id(root, APP)
        self.assertEqual(git(root, "status", "--porcelain"), before)
        self.assertEqual(before, " M App/View.swift\n?? App/New.swift\n")

    def test_marks_directories_with_a_slash(self):
        for path in APP + RUNNER:
            with self.subTest(path=path):
                if path.endswith("/"):
                    self.assertFalse((ROOT / path.rstrip("/")).is_file())
                else:
                    self.assertFalse((ROOT / path).is_dir())

    def test_every_flowreview_input_runs_the_app_jobs(self):
        for entry in sorted(set(APP + RUNNER)):
            path = f"{entry}nested/input" if entry.endswith("/") else entry
            with self.subTest(path=path):
                self.assertTrue(affects_app([path]))
