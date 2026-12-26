"""Prepare a bounded macOS original inspection or a single RAW stack repair."""

import argparse
import contextlib
import hashlib
import json
import os
import sqlite3
import stat
import tempfile
import time

from scripts.observability.originals import scope
from scripts.observability.sync import CATALOG, EPOCH


def selected_asset(db, pk, scope_id, provider, scope_name):
    row = db.execute(
        """
        SELECT native_id, revision FROM asset
        WHERE pk=? AND scope_id=? AND eligible AND operate_blocks=0
          AND NOT duplicate_in_scan AND NOT is_offline
          AND (?='immich' OR apple_visibility=1)
        """,
        (pk, scope_id, provider),
    ).fetchone()
    if row is None:
        raise ValueError("selected row is unavailable for the expected provider")
    native_id, revision = row
    return {"provider": provider, "scope": scope_name, "assetID": native_id}, revision


def select(db, apple_pks, *, jpeg=None, raw=None):
    if not 1 <= len(apple_pks) <= 100 or len(set(apple_pks)) != len(apple_pks):
        raise ValueError("specify 1 to 100 distinct Apple rows")
    stack = jpeg is not None or raw is not None
    if stack and (len(apple_pks) != 1 or jpeg is None or raw is None or jpeg == raw):
        raise ValueError("specify one Apple row and two distinct Immich rows")
    pks = [*apple_pks, jpeg, raw] if stack else apple_pks
    if not all(0 < pk < 2**63 for pk in pks):
        raise ValueError("invalid row number")
    apple_id, apple = scope(db, 0)
    immich_id, immich = scope(db, 1)
    items = []
    for pk in apple_pks:
        key, revision = selected_asset(db, pk, apple_id, "apple", apple)
        items.append(
            {
                "action": "stack" if stack else "inspect",
                "keys": [key],
                "revision": revision,
                "destination": {"provider": "immich", "scope": immich},
            }
        )
    if stack:
        items[0]["jpeg"], _ = selected_asset(db, jpeg, immich_id, "immich", immich)
        items[0]["raw"], _ = selected_asset(db, raw, immich_id, "immich", immich)
    return items


def encode(items):
    data = json.dumps(items, sort_keys=True, separators=(",", ":")).encode("ascii")
    return data, {
        "inspect": sum(item["action"] == "inspect" for item in items),
        "stack": sum(item["action"] == "stack" for item in items),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def stage(directory, data, expect):
    if data == b"[]" or len(data) > 1_048_576 or hashlib.sha256(data).hexdigest() != expect:
        raise ValueError("empty, oversized or changed plan")
    path = directory / f"audit-{expect}.json"
    # Publish complete manifests only. A stale, byte-identical handoff may
    # be restaged explicitly after the app's five-minute claim window.
    fd, temporary = tempfile.mkstemp(dir=directory)
    try:
        with os.fdopen(fd, "wb") as file:
            file.write(data)
        try:
            os.link(temporary, path)
        except FileExistsError:
            info = path.lstat()
            if (
                not stat.S_ISREG(info.st_mode)
                or info.st_uid != os.getuid()
                or info.st_nlink != 1
                or time.time() - getattr(info, "st_birthtime", info.st_ctime) <= 300
                or info.st_size != len(data)
                or path.read_bytes() != data
            ):
                raise
            path.unlink()
            os.link(temporary, path)
    finally:
        os.unlink(temporary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subcommands = parser.add_subparsers(dest="command", required=True)
    inspect = subcommands.add_parser("inspect")
    inspect.add_argument("apple_pks", type=int, nargs="+")
    stack = subcommands.add_parser("stack")
    stack.add_argument("apple_pk", type=int)
    stack.add_argument("--jpeg", type=int, required=True)
    stack.add_argument("--raw", type=int, required=True)
    for command in (inspect, stack):
        command.add_argument("--stage", metavar="EXPECTED_SHA256", help="stage the reviewed plan")
    args = parser.parse_args()
    try:
        with contextlib.closing(
            sqlite3.connect(CATALOG.as_uri() + "?mode=ro", uri=True, timeout=2)
        ) as db:
            db.execute("PRAGMA query_only=ON")
            db.execute("BEGIN")
            if db.execute("PRAGMA user_version").fetchone()[0] != EPOCH:
                raise ValueError("unsupported catalog")
            if args.command == "inspect":
                items = select(db, args.apple_pks)
            else:
                items = select(db, [args.apple_pk], jpeg=args.jpeg, raw=args.raw)
            data, summary = encode(items)
        if args.stage is not None:
            stage(CATALOG.parent, data, args.stage)
        print(json.dumps({**summary, "staged": args.stage is not None}))
    except (ValueError, sqlite3.Error, OSError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
