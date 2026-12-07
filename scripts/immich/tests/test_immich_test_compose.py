import io
import json
import runpy
import unittest
from pathlib import Path
from unittest.mock import patch

CHECKER = Path(__file__).parents[1] / "check_immich_test_compose.py"
IMAGE = "ghcr.io/immich-app/immich-server:v3.2.4"


def check_image(image):
    config = {"services": {"immich-server": {"image": image}}}
    with patch("sys.stdin", io.StringIO(json.dumps(config))):
        runpy.run_path(str(CHECKER))


class ImmichComposeTests(unittest.TestCase):
    def test_rejects_tag_only_or_malformed_digest(self):
        for image in (IMAGE, f"{IMAGE}@sha256:abc"):
            with (
                self.subTest(image=image),
                self.assertRaisesRegex(SystemExit, "immich-server:.*SHA-256 digest"),
            ):
                check_image(image)

    def test_accepts_sha256_digest(self):
        check_image(f"{IMAGE}@sha256:{'a' * 64}")
