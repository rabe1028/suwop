import tempfile
import unittest
from pathlib import Path

from scripts.repo.check_catalog_structure import violations


class CatalogStructureTests(unittest.TestCase):
    def test_only_the_shell_persistence_effect_is_forbidden(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "crates/suwop-core/src/app.rs"
            source.parent.mkdir(parents=True)
            source.write_text(
                "enum ShellOperation { Scan { scope: String }, Persist { body: Vec<u8> } }"
            )
            self.assertEqual(len(violations(root)), 1)
            source.write_text(
                "enum Other { Persist }\nenum ShellOperation { Scan { scope: String } }"
            )
            self.assertEqual(violations(root), [])

    def test_swift_lifetime_and_deployment(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "App/Model.swift"
            source.parent.mkdir()
            source.write_text(
                "struct Model {\n var list: [StoredAsset]\n let query: PHFetchResult<PHAsset>\n}"
            )
            self.assertEqual(len(violations(root)), 2)
            source.write_text("struct Gallery { var items: Array<UnifiedPhoto> }")
            self.assertEqual(len(violations(root)), 1)

            source.write_text(
                "struct Model {\n func page() {\n var list: [StoredAsset] = []\n }\n}"
            )
            self.assertEqual(violations(root), [])
            source.write_text("if #available(iOS 27, macOS 26.1, *) {}")
            self.assertEqual(len(violations(root)), 1)
