#!/usr/bin/env -S uv run --no-project python
"""Summarize local Suwop traces, with optional user-visible latency gates."""

import argparse
import itertools
import json
import math
from pathlib import Path
from statistics import median


def summarize(path):
    document = json.loads(Path(path).read_text())
    return summarize_events(document["traceEvents"], document.get("droppedEvents", 0))


def summarize_events(events, dropped=0):
    phases = {}
    for event in events:
        if event.get("ph") == "X":
            phases.setdefault(event["name"], []).append(event["dur"] / 1000)
    result = {"dropped_events": dropped, "phases": {}}
    for name, values in sorted(phases.items()):
        ordered = sorted(values)
        result["phases"][name] = {
            "count": len(values),
            "p50_ms": ordered[math.ceil(len(values) * 0.50) - 1],
            "p95_ms": ordered[math.ceil(len(values) * 0.95) - 1],
            "max_ms": max(values),
            "over_100ms": sum(value > 100 for value in values),
        }
    return result


WINDOWS = {
    "scan": ("refresh", "settled"),
    "S1": ("launch", "firstTiles"),
    "S2": ("scrollStart", "scrollEnd"),
    "S4": ("favoriteStart", "favoriteEnd"),
}


def byte_metrics(calls, *, allow_empty=False):
    if (not calls and not allow_empty) or not all(calls.values()):
        raise ValueError("Missing FFI calls")
    pairs = [pair for group in calls.values() for pair in group]
    if any(len(pair) != 2 or any(type(n) is not int or n <= 0 for n in pair) for pair in pairs):
        raise ValueError("Invalid FFI bytes")
    return {
        "ffi_calls": len(pairs),
        "ffi_request_max_bytes": max((pair[0] for pair in pairs), default=0),
        "ffi_response_max_bytes": max((pair[1] for pair in pairs), default=0),
        "ffi_total_bytes": sum(map(sum, pairs)),
    }


def measurement(app, trace):
    scenario = app["scenario"]
    marks = app["marks"]
    windowed = scenario == "windowS2"
    start, end = WINDOWS["S2" if windowed else scenario]
    required = {
        "launch",
        "initialize",
        "read",
        "refresh",
        "fullScan" if scenario == "scan" else "unchanged",
        "firstTiles",
        "settled",
        "end",
        start,
        end,
    }
    if scenario in ("scan", "S4"):
        required.add("persist")
    if scenario in ("S1", "S2", "S4") and "fullScan" in marks:
        raise ValueError("Unexpected full scan of the generated catalog")
    if windowed:
        required = {"launch", "layoutStart", "sections", "firstTiles", start, end, "end"}
        if app["rowsApplied"] < 1 or not app["scrollPageMs"] or app["frameProbeCapped"]:
            raise ValueError("Incomplete window measurement")
    if not required <= marks.keys():
        raise ValueError(f"Missing marks: {sorted(required - marks.keys())}")
    times = {key: mark["time"] for key, mark in marks.items()}
    check = "fullScan" if scenario == "scan" else "unchanged"
    order = ["launch", "initialize", "read", "refresh", check, "settled", "end"]
    if scenario == "S4":
        order[-1:] = [start, "persist", end, "end"]
    elif scenario == "scan":
        order.insert(5, "persist")
    if scenario == "S2":
        order[-1:] = [start, end, "end"]
    if windowed:
        order = ["launch", "layoutStart", "sections", "firstTiles", start, end, "end"]
    if any(times[a] > times[b] for a, b in itertools.pairwise(order)):
        raise ValueError("Invalid scenario timeline")
    if not times["launch"] < times["firstTiles"] <= times["end"]:
        raise ValueError("Missing first tiles")
    events = trace["traceEvents"]
    terminal = [e["ts"] for e in events if e["name"] == "galleryPerformanceEnd"]
    if (
        trace["droppedEvents"]
        or {e["pid"] for e in events} != {app["processID"]}
        or terminal != [app["finished"] * 1e6]
        or times["end"] > app["finished"]
    ):
        raise ValueError("Incomplete trace")
    window = [e for e in events if times[start] * 1e6 <= e["ts"] <= times[end] * 1e6]
    phases = summarize_events(window)["phases"]
    delay = phases.get("mainActorDelay")
    if not delay:
        raise ValueError("Missing main actor delay")
    components = {
        name: data["max_ms"]
        for name, data in phases.items()
        if name
        in {
            "nativeEffect",
            "snapshotBridge",
            "snapshotDecode",
            "snapshotPrepare",
            "resolve",
            "publish",
            "imageAuthority",
        }
    }
    if scenario in ("S2", "S4"):
        byte_metrics(app["setup"]["calls"])
    metrics = {
        "peak_phys_footprint_bytes": app["peakFootprint"],
        "first_tiles_ms": (times["firstTiles"] - times["launch"]) * 1000,
        "elapsed_ms": (times[end] - times[start]) * 1000,
        "cpu_ms": (marks[end]["cpu"] - marks[start]["cpu"]) * 1000,
        **{f"main_actor_{k}_ms": delay[f"{k}_ms"] for k in ("p50", "p95", "max")},
        **{f"phys_footprint_{k}_bytes": v["footprint"] for k, v in marks.items()},
        **byte_metrics(app["counters"]["calls"], allow_empty=scenario == "S2"),
    }
    commits = app["counters"]["commitMs"]
    if windowed:
        pages = sorted(app["scrollPageMs"])
        metrics["gallery_page_p95_ms"] = pages[math.ceil(0.95 * len(pages)) - 1]
        metrics["layout_sections_ms"] = (times["sections"] - times["layoutStart"]) * 1000
        components["galleryPage"] = max(pages)
    elif scenario == "S2":
        page = phases.get("galleryPage")
        if not page:
            raise ValueError("Missing gallery page timings while scrolling")
        metrics["gallery_page_p95_ms"] = page["p95_ms"]
        components["galleryPage"] = page["max_ms"]
    else:
        if not commits or any(not math.isfinite(ms) or ms < 0 for ms in commits):
            raise ValueError("Missing or invalid FULL commit timing")
        metrics["full_commit_ms"] = commits[-1]
    if any(not math.isfinite(n) or n < 0 for n in metrics.values()) or any(
        not 0 < mark["footprint"] <= app["peakFootprint"]
        or not math.isfinite(mark["time"])
        or not math.isfinite(mark["cpu"])
        for mark in marks.values()
    ):
        raise ValueError("Invalid measurement")
    return {
        "metrics": metrics,
        "limiter": max(components, key=components.get, default=None),
        "phase_max_ms": components,
        "os": app["operatingSystem"],
        "pid": app["processID"],
    }


def distribution(rows):
    keys = rows[0]["metrics"].keys()
    if any(row["metrics"].keys() != keys for row in rows):
        raise ValueError("Inconsistent metrics")
    result = {}
    for key in keys:
        values = [row["metrics"][key] for row in rows]
        result[key] = {
            "median": median(values),
            "min": min(values),
            "max": max(values),
            "spread": max(values) - min(values),
        }
    return {"runs": len(rows), "metrics": result, "limiters": [row["limiter"] for row in rows]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace")
    parser.add_argument("--before")
    parser.add_argument("--max-ui-delay-p95-ms", type=float)
    parser.add_argument("--max-ui-delay-ms", type=float)
    parser.add_argument("--max-snapshot-decode-p95-ms", type=float)
    parser.add_argument("--max-preview-p95-ms", type=float)
    parser.add_argument("--max-preview-request-p95-ms", type=float)
    parser.add_argument("--max-snapshot-runtime-p95-ms", type=float)
    args = parser.parse_args()
    after = summarize(args.trace)
    report = {"after": after}
    if args.before:
        report["before"] = summarize(args.before)
    failures = []
    for name, limit in [
        ("snapshotRuntime", args.max_snapshot_runtime_p95_ms),
        ("snapshotDecode", args.max_snapshot_decode_p95_ms),
        ("mainActorDelay", args.max_ui_delay_p95_ms),
        ("previewImage", args.max_preview_p95_ms),
        ("previewRequest", args.max_preview_request_p95_ms),
    ]:
        if limit is not None:
            observed = after["phases"].get(name)
            if observed is None or observed["p95_ms"] > limit:
                failures.append(f"{name}: missing samples or p95 exceeds {limit} ms")
    if args.max_ui_delay_ms is not None:
        observed = after["phases"].get("mainActorDelay")
        if observed is None or observed["max_ms"] > args.max_ui_delay_ms:
            failures.append(
                f"mainActorDelay: missing samples or maximum exceeds {args.max_ui_delay_ms} ms"
            )
    if after["dropped_events"]:
        failures.append("Trace was truncated; repeat with a shorter scenario")
    report["failures"] = failures
    print(json.dumps(report, indent=2))
    return bool(failures)


if __name__ == "__main__":
    raise SystemExit(main())
