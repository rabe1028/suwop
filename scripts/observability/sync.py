"""Read-only local Suwop catalog diagnostics. Never contact a photo provider."""

import argparse
import contextlib
import json
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

from scripts.observability import monitor

CATALOG = (
    Path.home()
    / "Library/Containers/jp.rabe1028.suwop.mac/Data"
    / "Library/Application Support/Suwop/catalog.sqlite3"
)
EPOCH = 10
COUNTS = """
SELECT count(*),
       count(*) FILTER (WHERE a.fingerprints_complete),
       count(*) FILTER (WHERE NOT a.fingerprints_complete AND h.key IS NOT NULL),
       count(*) FILTER (WHERE a.fingerprints_complete AND EXISTS (
          SELECT 1 FROM asset b JOIN scope t ON t.id=b.scope_id
          WHERE b.photo_id=a.photo_id AND t.provider=1 AND b.fingerprints_complete
       ))
FROM scope s JOIN asset a ON a.scope_id=s.id
LEFT JOIN kv h ON h.key='apple.past.v1.'||a.pk
WHERE s.provider=0 AND a.pk<=?
"""


def counter(row, name):
    value = row.get(name, 0)
    if type(value) is not int or not 0 <= value < 2**63:
        raise ValueError("invalid checkpoint")
    return value


def snapshot(path, through=None):
    # One short WAL snapshot per sample, closed before sleeping. Do not use
    # immutable=1 (it ignores live WAL changes) or the app's migrating open.
    with contextlib.closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True, timeout=2)) as db:
        db.execute("PRAGMA query_only=ON")
        db.execute("BEGIN")
        if db.execute("PRAGMA user_version").fetchone()[0] != EPOCH:
            raise ValueError("unsupported catalog")
        result = db.execute("SELECT body FROM kv WHERE key='apple.index.v1'").fetchone()
        state = json.loads(result[0]) if result else {}
        lanes = {"local": None, "cloud": None}
        for cursor in (state, state.get("other", {})):
            if not counter(cursor, "latest"):
                continue
            if type(cursor["network"]) is not bool:
                raise ValueError("invalid lane")
            name = "cloud" if cursor["network"] else "local"
            lanes[name] = {
                k: counter(cursor, k) for k in ("after", "through", "visited", "verified", "cloud")
            }
        repair = state.get("recheck")
        lanes["recheck"] = (
            {k: counter(repair, k) for k in ("after", "through", "visited", "verified", "cloud")}
            if repair
            else None
        )
        job = db.execute("SELECT body FROM kv WHERE key='apple.recheckCloud.v1'").fetchone()
        lanes["scopedCloud"] = None
        if job:
            value = json.loads(job[0])
            lanes["scopedCloud"] = {
                "total": len(value["targets"]),
                **{
                    k: counter(value, k)
                    for k in (
                        "through",
                        "position",
                        "deferred",
                        "verified",
                        "failed",
                        "skipped",
                        "attempts",
                        "consecutive",
                    )
                },
            }
        total, verified, past, paired = db.execute(COUNTS, (through or 2**63 - 1,)).fetchone()
        return {
            "version": 1,
            "at": int(time.time()),
            "throughPk": through,
            "apple": {
                "total": total,
                "verified": verified,
                "historical": past,
                "unverified": total - verified - past,
                "verifiedWithImmichMember": paired,
            },
            "checkpoints": lanes,
        }


def telemetry():
    try:
        state = json.loads((monitor.ROOT / "status.json").read_text())
        values = state["metrics"]
        if not state["pid"] or not 0 <= time.time() - values["at"] <= 100:
            return None
        if state["pid"] != monitor.process()[0]:
            return None
        return {
            "pid": state["pid"],
            "cpuPercent": state.get("cpuPercent"),
            **{
                k: values.get(k)
                for k in (
                    "at",
                    "cpuSeconds",
                    "peakRSSBytes",
                    "freeBytes",
                    "catalogBytes",
                    "temporaryBytes",
                    "receivedBytes",
                )
            },
        }
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        return None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path, help="read an alternate catalog without telemetry")
    parser.add_argument("--through-pk", type=int, help="include Apple rows up to this catalog PK")
    parser.add_argument("--samples", type=int, default=1, help="number of JSON lines (1-2880)")
    parser.add_argument("--interval", type=int, default=30, help="seconds between samples (5-3600)")
    args = parser.parse_args(argv)
    if args.through_pk is not None and not 0 < args.through_pk < 2**63:
        parser.error("--through-pk must be a positive SQLite integer")
    if not 1 <= args.samples <= 2880 or not 5 <= args.interval <= 3600:
        parser.error("invalid samples or interval")
    try:
        for i in range(args.samples):
            if i:
                time.sleep(args.interval)
            row = snapshot((args.catalog or CATALOG).absolute(), args.through_pk)
            row["telemetry"] = None if args.catalog else telemetry()
            print(json.dumps(row, allow_nan=False), flush=True)
    except (sqlite3.Error, OSError, ValueError, TypeError, KeyError, AttributeError):
        print("Cannot read a compatible Suwop catalog.", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
