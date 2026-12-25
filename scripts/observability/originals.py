"""Prepare a bounded, one-shot macOS copy of catalogued Apple still originals."""

import argparse
import contextlib
import hashlib
import json
import os
import sqlite3

from scripts.observability.sync import CATALOG, EPOCH

# This is only a shortlist. The running app authenticates both providers and
# Rust checks the selection again against current state and exported bytes.
CANDIDATES = """
SELECT a.pk, a.native_id, a.revision
FROM asset a JOIN scope s ON s.id=a.scope_id
WHERE a.scope_id=? AND a.pk<=? AND a.apple_visibility=1 AND a.fingerprints_complete
  AND a.eligible AND NOT (a.operate_blocks OR a.hard_blocks OR a.soft_blocks)
  AND a.photo_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM asset b WHERE b.photo_id=a.photo_id AND b.scope_id=?)
  AND NOT EXISTS (SELECT 1 FROM fence f
                  WHERE f.provider=0 AND f.scope=s.name AND f.native_id=a.native_id)
  AND NOT EXISTS (SELECT 1 FROM receipt_member m
                  WHERE m.provider=0 AND m.scope=s.name AND m.native_id=a.native_id)
  AND NOT EXISTS (
    SELECT 1 FROM asset_resource r
    JOIN asset_resource m ON m.sha1=r.sha1 AND m.role<>4
    JOIN asset b ON b.pk=m.asset_pk
    WHERE r.asset_pk=a.pk AND r.role<>4 AND b.scope_id=?
  )
ORDER BY a.pk
"""


def scope(db, provider):
    rows = db.execute("SELECT id,name,access FROM scope WHERE provider=?", (provider,)).fetchall()
    if len(rows) != 1 or rows[0][2] != 0:
        raise ValueError("expected one full-access account per provider")
    return rows[0][:2]


def select(db, through, limit):
    if not 0 < through < 2**63 or not 1 <= limit <= 100:
        raise ValueError("invalid selection bounds")
    source, apple = scope(db, 0)
    target, immich = scope(db, 1)
    items = []
    for pk, native, revision in db.execute(CANDIDATES, (source, through, target, target)):
        resources = db.execute(
            "SELECT role,sha1,bytes FROM asset_resource "
            "WHERE asset_pk=? AND role<>4 ORDER BY ordinal",
            (pk,),
        ).fetchall()
        if sorted(r[0] for r in resources) not in ([0], [0, 1]):
            continue
        if not all(isinstance(h, bytes) and len(h) == 20 and n and n > 0 for _, h, n in resources):
            raise ValueError("missing original fingerprint")
        items.append(
            {
                "keys": [{"provider": "apple", "scope": apple, "assetID": native}],
                "destination": {"provider": "immich", "scope": immich},
                "revision": revision,
                "originals": [
                    ["rawImage" if role else "image", h.hex(), n] for role, h, n in resources
                ],
            }
        )
        if len(items) == limit:
            break
    return items


def verification(db, pk):
    # Bind a single published, interrupted copy. Rust rechecks the receipt
    # and all fingerprints and can finish only by reading back the destination.
    source, apple = scope(db, 0)
    _, immich = scope(db, 1)
    rows = db.execute(
        """
        SELECT a.native_id, r.id FROM asset a
        JOIN receipt_member m ON m.native_id=a.native_id AND m.provider=0 AND m.scope=?
        JOIN receipt r ON r.id=m.receipt_id AND r.phase=0 AND r.intent=0
          AND r.destination_provider=1 AND r.destination_scope=?
        WHERE a.scope_id=? AND a.pk=? AND a.fingerprints_complete
        """,
        (apple, immich, source, pk),
    ).fetchall()
    if len(rows) != 1:
        raise ValueError("expected a single interrupted copy")
    native, receipt = rows[0]
    return {
        "keys": [{"provider": "apple", "scope": apple, "assetID": native}],
        "verifyReceipt": receipt,
    }


def encode(items):
    data = json.dumps(items, sort_keys=True, separators=(",", ":")).encode()
    resources = [r for item in items for r in item.get("originals", [])]
    return data, {
        "count": sum("originals" in item for item in items),
        "verifyOnly": sum("verifyReceipt" in item for item in items),
        "files": len(resources),
        "rawPairs": sum(r[0] == "rawImage" for r in resources),
        "bytes": sum(r[2] for r in resources),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def stage(directory, data, expect):
    if data == b"[]" or len(data) > 1048576 or hashlib.sha256(data).hexdigest() != expect:
        raise ValueError("empty, oversized or changed plan")
    path = directory / f"copy-{expect}.json"
    with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb") as out:
        out.write(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--through-pk", type=int, help="copy candidates up to this Apple row")
    parser.add_argument("--verify-pk", type=int, help="first recheck a saved copy, without upload")
    parser.add_argument("--limit", type=int, default=100)
    parser.add_argument(
        "--stage", metavar="EXPECTED_SHA256", help="stage the reviewed plan for Suwop"
    )
    args = parser.parse_args()
    try:
        with contextlib.closing(sqlite3.connect(CATALOG.as_uri() + "?mode=ro", uri=True)) as db:
            db.execute("BEGIN")
            if db.execute("PRAGMA user_version").fetchone()[0] != EPOCH:
                raise ValueError("unsupported catalog")
            items = []
            if args.verify_pk is not None:
                if not 0 < args.verify_pk < 2**63:
                    raise ValueError("invalid verification row")
                items.append(verification(db, args.verify_pk))
            if args.through_pk is not None:
                items.extend(select(db, args.through_pk, args.limit))
            elif args.verify_pk is None:
                raise ValueError("specify --through-pk or --verify-pk")
            if len(items) > 100:
                raise ValueError("reduce --limit to fit verification and copies in 100 items")
            data, summary = encode(items)
        if args.stage is not None:
            stage(CATALOG.parent, data, args.stage)
        print(json.dumps({**summary, "staged": args.stage is not None}))
    except (ValueError, sqlite3.Error, OSError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
