from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from scripts.repo.check_architecture import ROOT, violations


class ArchitectureTest(TestCase):
    def test_index_archive_may_encrypt_but_not_hash(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            file = root / "Sources/SuwopShell/IndexArchive.swift"
            file.parent.mkdir(parents=True)
            file.write_text("import enum CryptoKit.AES\nimport struct CryptoKit.SymmetricKey")
            self.assertEqual(violations(root), [])
            for bad in ("import CryptoKit", "import struct CryptoKit.SHA256", "SHA256.hash()"):
                file.write_text(bad)
                self.assertTrue(violations(root))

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

    def test_core_manifest_excludes_rusqlite(self):
        relative = Path("crates/suwop-core/Cargo.toml")
        with TemporaryDirectory() as temp:
            root = Path(temp)
            probe = root / relative
            probe.parent.mkdir(parents=True)
            probe.write_text(
                (ROOT / relative).read_text() + '\n[dependencies.db]\npackage = "rusqlite"\n'
            )
            self.assertEqual(violations(root), [f"{relative}: core must not depend on rusqlite"])

    def test_crates_depend_only_on_allowed_layers(self):
        cases = (
            ("suwop-domain", '[dependencies]\nserde = "1"', []),
            (
                "suwop-domain",
                '[dependencies]\nsuwop-repository = "0.1"',
                ["suwop-domain must not depend on suwop-repository"],
            ),
            (
                "suwop-domain",
                '[dependencies.db]\npackage = "rusqlite"',
                ["domain must stay free of I/O libraries, found rusqlite"],
            ),
            (
                "suwop-repository",
                '[dependencies.hidden]\npackage = "suwop-core"',
                ["suwop-repository must not depend on suwop-core"],
            ),
            (
                "suwop-repository",
                '[target."cfg(unix)".dependencies]\nsuwop-ffi = "0.1"',
                ["suwop-repository must not depend on suwop-ffi"],
            ),
            ("suwop-repository", '[dev-dependencies]\nsuwop-core = "0.1"', []),
            ("suwop-new", "", ["declare the layer of suwop-new in CRATE_LAYERS"]),
        )
        for crate, body, expected in cases:
            with self.subTest(crate=crate, body=body), TemporaryDirectory() as temp:
                root = Path(temp)
                relative = Path("crates") / crate / "Cargo.toml"
                (root / relative).parent.mkdir(parents=True)
                (root / relative).write_text(f'[package]\nname = "{crate}"\n{body}\n')
                self.assertEqual(violations(root), [f"{relative}: {e}" for e in expected])

    def test_catalog_keeps_sqlite_types_private(self):
        relative = Path("crates/suwop-repository/src/lib.rs")
        with TemporaryDirectory() as temp:
            root = Path(temp)
            probe = root / relative
            probe.parent.mkdir(parents=True)
            source = (ROOT / relative).read_text() + "\nuse rusqlite::Connection as Db;\n"
            probe.write_text(source + "pub fn open() { let _ = Db::open_in_memory(); }")
            self.assertEqual(violations(root), [])
            for item in (
                "pub use rusqlite::Connection;",
                "pub fn open(\n) -> rusqlite::Result<Db> { todo!() }",
                "pub struct Store { pub db: Db }",
                "pub enum Error { Database(rusqlite::Error) }",
                "pub type Database = Db;",
            ):
                with self.subTest(item=item):
                    probe.write_text(source + item)
                    self.assertEqual(violations(root), [f"{relative}: catalog exposes rusqlite"])

    def test_repository_respects_architecture(self):
        self.assertEqual(violations(ROOT), [])
