import contextlib
import io
import json
import sqlite3
import stat
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

from scripts.observability import audit


class AuditTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript("""
            CREATE TABLE scope(id,name,access,provider);
            INSERT INTO scope VALUES(1,'apple-private',0,0),(2,'immich-private',0,1);
            CREATE TABLE asset(pk,native_id,revision,scope_id,eligible,operate_blocks,
                               duplicate_in_scan,is_offline,apple_visibility);
            INSERT INTO asset VALUES
                (1,'source','rev1',1,1,0,0,0,1),
                (2,'jpeg','immich-rev2',2,1,0,0,0,0),
                (3,'raw','immich-rev3',2,1,0,0,0,0),
                (4,'other-source','rev4',1,1,0,0,0,1),
                (5,'hidden-source','rev5',1,1,0,0,0,2);
        """)

    def test_inspection_payload_and_bounded_selection(self):
        items = audit.select(self.db, [4, 1])
        self.assertEqual([item["revision"] for item in items], ["rev4", "rev1"])
        self.assertEqual(set(items[0]), {"action", "keys", "revision", "destination"})
        self.assertEqual(items[0]["action"], "inspect")
        self.assertEqual(items[0]["keys"][0]["provider"], "apple")
        self.assertEqual(items[0]["destination"]["provider"], "immich")
        for pks in ([], [1, 1], [2], [5], [0], [2**63], list(range(1, 102))):
            with self.subTest(pks=pks), self.assertRaises(ValueError):
                audit.select(self.db, pks)

    def test_stack_payload_binds_two_explicit_immich_rows(self):
        item = audit.select(self.db, [1], jpeg=2, raw=3)[0]
        self.assertEqual(item["action"], "stack")
        self.assertEqual(item["jpeg"]["assetID"], "jpeg")
        self.assertEqual(item["raw"]["assetID"], "raw")
        self.assertEqual(item["raw"]["provider"], "immich")
        for jpeg, raw in ((1, 3), (2, 2), (2, 999), (None, 3)):
            with self.subTest(jpeg=jpeg, raw=raw), self.assertRaises(ValueError):
                audit.select(self.db, [1], jpeg=jpeg, raw=raw)
        with self.assertRaises(ValueError):
            audit.select(self.db, [1, 4], jpeg=2, raw=3)
        self.db.execute("INSERT INTO scope VALUES(3,'other-immich',0,1)")
        with self.assertRaises(ValueError):
            audit.select(self.db, [1], jpeg=2, raw=3)

    def test_digest_binds_the_preview_and_staging_is_private_and_exclusive(self):
        data, report = audit.encode(audit.select(self.db, [1]))
        self.assertEqual((report["inspect"], report["stack"]), (1, 0))
        self.assertNotIn("private", str(report))
        digest = report["sha256"]
        self.db.execute("UPDATE asset SET revision='changed' WHERE pk=1")
        changed, _ = audit.encode(audit.select(self.db, [1]))
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            with self.assertRaises(ValueError):
                audit.stage(directory, changed, digest)
            self.assertEqual(list(directory.iterdir()), [])
            audit.stage(directory, data, digest)
            path = directory / f"audit-{digest}.json"
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
            self.assertEqual(path.read_bytes(), data)
            with self.assertRaises(FileExistsError):
                audit.stage(directory, data, digest)
            with patch.object(audit.time, "time", return_value=path.stat().st_ctime + 301):
                audit.stage(directory, data, digest)
                self.assertEqual(path.read_bytes(), data)
                path.write_bytes(b"unrelated")
                with self.assertRaises(FileExistsError):
                    audit.stage(directory, data, digest)
                self.assertEqual(path.read_bytes(), b"unrelated")

    def test_cli_preview_does_not_stage_until_explicitly_requested(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "catalog.sqlite3"
            with contextlib.closing(sqlite3.connect(path)) as db:
                self.db.backup(db)
                db.execute("PRAGMA user_version=10")
            args = ["audit", "inspect", "1"]
            with patch.object(audit, "CATALOG", path):
                with patch.object(sys, "argv", args), redirect_stdout(io.StringIO()) as stdout:
                    audit.main()
                preview = json.loads(stdout.getvalue())
                self.assertFalse(preview["staged"])
                self.assertEqual(list(path.parent.glob("audit-*.json")), [])
                with (
                    patch.object(sys, "argv", [*args, "--stage", preview["sha256"]]),
                    redirect_stdout(io.StringIO()) as stdout,
                ):
                    audit.main()
                self.assertTrue(json.loads(stdout.getvalue())["staged"])
                self.assertEqual(len(list(path.parent.glob("audit-*.json"))), 1)
