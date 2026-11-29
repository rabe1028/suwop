import unittest
from compile import ROOT, REGISTRY, compile_plan


class RegistryTests(unittest.TestCase):
    def setUp(self):
        self.feature = (ROOT / "video.feature").read_text()

    def test_exact_plan(self):
        self.assertEqual(compile_plan(self.feature), REGISTRY)

    def test_unknown(self):
        with self.assertRaisesRegex(ValueError, "0 matches"):
            compile_plan(self.feature.replace("open its edit menu", "delete the video"))

    def test_ambiguous(self):
        with self.assertRaisesRegex(ValueError, "2 matches"):
            compile_plan(self.feature, [*REGISTRY, REGISTRY[0]])

    def test_invalid_order(self):
        with self.assertRaisesRegex(ValueError, "transition sequence"):
            compile_plan(self.feature.replace("    And I cancel the destination change\n", ""))
