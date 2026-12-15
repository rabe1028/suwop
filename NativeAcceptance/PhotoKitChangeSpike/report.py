import json
import sys
from pathlib import Path

STEPS = [
    "insert",
    "edit",
    "favorite",
    "unfavorite",
    "albumCreate",
    "albumAdd",
    "albumRemove",
    "hide",
    "unhide",
    "albumDelete",
    "delete",
]
TYPES = ("asset", "assetCollection", "collectionList")
KINDS = ("inserted", "updated", "deleted")


def validate(report):
    print(report["system"], report["access"], report["mode"])
    if "error" in report:
        raise ValueError(report["error"])
    if report["mode"] in ("memory", "control"):
        sample = report["memory"]
        metrics = ["beforeBytes", "releasedBytes"]
        if report["mode"] == "memory":
            metrics += [
                "observerCount",
                "scannerCount",
                "observerBytes",
                "bothBytes",
                "enumeratedBytes",
            ]
        for key in metrics:
            print(key, int(sample[key]))
        return

    script = report.get("script")
    rows = script["observations"] if script else [report["manual"]]
    errors = []
    for row in rows:
        op = row["operation"]
        if "operationError" in row or "historyError" in row:
            errors.append((op, row.get("operationError"), row.get("historyError")))
            continue
        if not row["before"] or not row["after"]:
            raise ValueError("Missing token")
        hits = []
        for change in row["history"]:
            for obj in TYPES:
                details = change[obj]
                if "error" in details:
                    errors.append((op, obj, details["error"]))
                    continue
                for kind in KINDS:
                    ids = details[kind]
                    if script:
                        ids = [key for key in ("asset", "album") if script.get(key) in ids]
                    if ids:
                        hits.append((obj, kind, ids))
        print(op, hits, "callbacksMs", row["callbacksMs"], "windowMs", row["windowMs"])
        if not row["callbacksMs"]:
            print(
                "Limited: bare change observer and full scan"
                if row["access"] == "limited"
                else "R4: poll token every 60 s in foreground"
            )
        if op.removeprefix("manual-") in ("hide", "unhide", "delete") and not any(
            obj == "asset" and (not script or "asset" in ids) for obj, _, ids in hits
        ):
            print("R4: escalate to owner and use full streamed scans at each checkpoint")
    if errors:
        raise ValueError(errors)
    if script and (
        [row["operation"] for row in rows] != STEPS or not script["asset"] or not script["album"]
    ):
        raise ValueError("Incomplete fixture observations")


if __name__ == "__main__":
    validate(json.loads(Path(sys.argv[1]).read_text()))
