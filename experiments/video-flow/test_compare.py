import json
import tempfile
import unittest
from pathlib import Path
from compare import compare, downloaded_sides


class ComparisonTests(unittest.TestCase):
    def test_changed_action_and_missing_base(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, action in [("base", "oldAction"), ("head", "newAction")]:
                (root / name).mkdir()
                steps = [dict(state="viewer", action=action, status="合成例", image_sha256=None)]
                (root / name / "evidence.json").write_text(json.dumps(dict(steps=steps)))
            dest = root / "compare.html"
            compare(root / "base", root / "head", dest)
            self.assertIn("変更 · 操作", dest.read_text())
            compare(None, root / "head", dest)
            self.assertIn("比較保留 · base 未取得", dest.read_text())

    def test_single_download_is_flat_and_must_identify_the_head(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            data = dict(steps=[dict(state="viewer", action="open", status="合成例", image_sha256=None)],
                        provenance=dict(base_sha="a", pr_head_sha="b", tested_app_sha="b"))
            evidence = root / "evidence.json"
            evidence.write_text(json.dumps(data))
            dest = root / "review.html"
            compare(*downloaded_sides(root), dest)
            self.assertIn("比較保留 · base 未取得", dest.read_text())
            data["provenance"]["tested_app_sha"] = "a"
            evidence.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "tested PR head"):
                downloaded_sides(root)

    def test_two_downloads_use_named_directories(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            base = root / "video-flow-base"
            base.mkdir()
            (base / "evidence.json").write_text("{}")
            self.assertEqual(downloaded_sides(root), (base, root / "video-flow-head"))
