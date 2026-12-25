import contextlib
import io
import json
import sqlite3
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts.observability import sync


class SyncTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "a ?# catalog"
        self.db = sqlite3.connect(self.path)
        self.addCleanup(self.db.close)
        self.db.executescript("""
          PRAGMA journal_mode=WAL;
          PRAGMA user_version=10;
          CREATE TABLE kv (key TEXT PRIMARY KEY,body TEXT);
          CREATE TABLE scope (id INTEGER PRIMARY KEY,provider INTEGER);
          CREATE TABLE asset (pk INTEGER PRIMARY KEY, scope_id, photo_id, fingerprints_complete);
          INSERT INTO scope VALUES (1,0),(2,1);
          INSERT INTO asset VALUES (1,1,1,1),(2,1,2,0),(3,1,3,0),(4,1,4,0),
              (5,2,1,1),(6,2,1,1),(7,2,2,1);
          INSERT INTO kv VALUES ('apple.past.v1.2','private');
        """)

    def test_wal_counts_once_without_disclosing_body_or_mixing_scopes(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(sync.main(["--catalog", str(self.path), "--through-pk", "3"]), 0)
        report = json.loads(output.getvalue())
        self.assertNotIn("private", output.getvalue())
        self.assertIsNone(report["telemetry"])
        self.assertEqual(
            report["apple"],
            {
                "total": 3,
                "verified": 1,
                "unverified": 1,
                "historical": 1,
                "verifiedWithImmichMember": 1,
            },
        )
        self.assertEqual(sync.snapshot(self.path)["apple"]["total"], 4)
        self.db.execute("UPDATE asset SET fingerprints_complete=1 WHERE pk=3")
        self.assertEqual(sync.snapshot(self.path)["apple"]["verified"], 1)
        self.db.commit()
        self.assertEqual(sync.snapshot(self.path)["apple"]["verified"], 2)

    def test_independent_checkpoints_in_either_order(self):
        for first in (False, True):
            local = {"latest": 3, "network": False, "after": 3}
            cloud = {"latest": 3, "network": True, "after": 1}
            a, b = (cloud, local) if first else (local, cloud)
            data = {**a, "other": b, "recheck": {"after": 2, "through": 3, "cloud": 1}}
            with self.db:
                self.db.execute("REPLACE INTO kv VALUES ('apple.index.v1',?)", (json.dumps(data),))
            lanes = sync.snapshot(self.path)["checkpoints"]
            self.assertEqual(lanes["local"]["after"], 3)
            self.assertEqual(lanes["cloud"]["after"], 1)
            self.assertEqual(lanes["recheck"]["cloud"], 1)

    def test_scoped_cloud_reports_counts_without_identifiers(self):
        job = {"targets": [[2, "private"]], "session": "private", "through": 3, "attempts": 1}
        with self.db:
            self.db.execute("INSERT INTO kv VALUES ('apple.recheckCloud.v1',?)", (json.dumps(job),))
        report = sync.snapshot(self.path)
        self.assertNotIn("private", json.dumps(report))
        lane = report["checkpoints"]["scopedCloud"]
        self.assertEqual((lane["total"], lane["position"], lane["attempts"]), (1, 0, 1))

    def test_missing_or_legacy_is_never_created_or_migrated(self):
        missing = self.path.with_name("missing")
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(sync.main(["--catalog", str(missing)]), 1)
            self.assertFalse(missing.exists())
            self.db.execute("PRAGMA user_version=9")
            self.assertEqual(sync.main(["--catalog", str(self.path)]), 1)
        self.assertEqual(self.db.execute("PRAGMA user_version").fetchone(), (9,))

    def test_stale_observations_are_not_current(self):
        with patch.object(sync.monitor, "ROOT", self.path.parent):
            (self.path.parent / "status.json").write_text('{"pid":1,"metrics":{"at":1}}')
            self.assertIsNone(sync.telemetry())
