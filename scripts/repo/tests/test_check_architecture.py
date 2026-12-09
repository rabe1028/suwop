from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from scripts.repo.check_architecture import violations


class ArchitectureTest(TestCase):
    def test_rejects_swift_domain_comparisons(self):
        cases = (
            ("view?.state.schemaVersion == 12", "library schema comparisons"),
            ('request.method == "PUT"', "HTTP method literal comparisons"),
            ("ticket.expectedSha1 == digest", "expected SHA-1 comparisons"),
            ("digest == ticket.expectedSha1", "expected SHA-1 comparisons"),
        )
        with TemporaryDirectory() as temp:
            root = Path(temp)
            for directory in ("App", "Sources/SuwopShell"):
                probe = root / directory / "Probe.swift"
                probe.parent.mkdir(parents=True)
                for source, rule in cases:
                    with self.subTest(directory=directory, source=source):
                        probe.write_text(source)
                        self.assertEqual(
                            violations(root),
                            [f"{directory}/Probe.swift: {rule} must live in suwop-core"],
                        )
                probe.unlink()

    def test_keeps_existing_native_method_guard_without_exempting_new_comparisons(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            probe = root / "App/TransferSubmission.swift"
            probe.parent.mkdir()
            probe.write_text('guard request.method == "DELETE" else { return }')
            self.assertEqual(violations(root), [])
            with probe.open("a") as lines:
                lines.write('\nguard request.method == "DELETE" else { return }')
            self.assertEqual(
                violations(root),
                [
                    "App/TransferSubmission.swift: "
                    "HTTP method literal comparisons must live in suwop-core"
                ],
            )
