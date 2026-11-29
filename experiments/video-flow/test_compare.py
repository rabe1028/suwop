import json
import tempfile
import unittest
from pathlib import Path
from compare import compare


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
