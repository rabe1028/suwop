import sqlite3
import tempfile
import unittest
from pathlib import Path

from scripts.observability import originals


class OriginalsTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript("""
            CREATE TABLE scope(id,name,access,provider);
            INSERT INTO scope VALUES(1,'private',0,0),(2,'target',0,1);
            CREATE TABLE asset(pk,native_id,revision,scope_id,apple_visibility,
                              fingerprints_complete,
                               eligible,operate_blocks,hard_blocks,soft_blocks,photo_id);
            CREATE TABLE receipt_member(provider,scope,native_id);
            CREATE TABLE fence(provider,scope,native_id);
            CREATE TABLE asset_resource(asset_pk,ordinal,role,sha1,bytes);
            INSERT INTO asset VALUES(1,'a','rev',1,1,1,1,0,0,0,1),(2,'b','rev',1,1,1,1,0,0,0,2),
                                    (3,'c','rev',2,0,1,1,0,0,0,3);
            INSERT INTO asset_resource VALUES(1,2,0,zeroblob(20),9),(1,1,1,randomblob(20),17),
                                              (1,3,4,NULL,NULL),(2,1,0,randomblob(20),100);
        """)

    def test_bound_plan_is_private_and_exclusive(self):
        items = originals.select(self.db, 1, 100)
        self.assertEqual(items, originals.select(self.db, 2, 1))
        self.assertEqual(items[0]["originals"][0][0], "rawImage")
        data, report = originals.encode(items)
        self.assertEqual((report["files"], report["bytes"], report["rawPairs"]), (2, 26, 1))
        self.assertNotIn("private", str(report))
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            digest = report["sha256"]
            self.db.execute("UPDATE asset SET revision='changed'")
            changed, _ = originals.encode(originals.select(self.db, 1, 100))
            with self.assertRaises(ValueError):
                originals.stage(directory, changed, digest)
            originals.stage(directory, data, digest)
            with self.assertRaises(FileExistsError):
                originals.stage(directory, data, digest)

    def test_verify_only_does_not_include_an_upload(self):
        self.db.executescript("""
            ALTER TABLE receipt_member ADD COLUMN receipt_id;
            CREATE TABLE receipt(id,phase,intent,destination_provider,destination_scope);
            INSERT INTO receipt_member VALUES(0,'private','a','row');
            INSERT INTO receipt VALUES('row',0,0,1,'target');
        """)
        item = originals.verification(self.db, 1)
        self.assertEqual(item["verifyReceipt"], "row")
        self.assertNotIn("originals", item)
        _, report = originals.encode([item])
        self.assertEqual((report["count"], report["verifyOnly"]), (0, 1))
        self.db.execute("UPDATE receipt SET intent=1")
        with self.assertRaises(ValueError):
            originals.verification(self.db, 1)

    def test_partial_overlap_receipts_fences_and_ambiguous_scope(self):
        self.db.execute("INSERT INTO asset_resource VALUES(3,1,0,zeroblob(20),9)")
        self.assertFalse(originals.select(self.db, 1, 100))
        self.db.commit()
        self.db.execute("INSERT INTO receipt_member VALUES(0,'private','b')")
        self.assertFalse(originals.select(self.db, 2, 100))
        self.db.rollback()
        self.db.execute("INSERT INTO fence VALUES(0,'private','b')")
        self.assertFalse(originals.select(self.db, 2, 100))
        self.db.execute("INSERT INTO scope VALUES(3,'other',0,1)")
        with self.assertRaises(ValueError):
            originals.select(self.db, 2, 100)
