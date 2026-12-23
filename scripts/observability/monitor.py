"""Bounded local diagnostics. No library access, credentials or network clients."""

import contextlib
import json
import math
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path.home() / "Library/Application Support/SuwopObservability"
APP = Path.home() / "Applications/Suwop.app/Contents/MacOS/SuwopmacOS"
GIB = 1 << 30
CPU_LIMIT = 50
COOLDOWN = 1800
METRICS = {
    "active",
    "candidates",
    "visited",
    "hintSteps",
    "hintAttempts",
    "hintDeferred",
    "hintHTTPStatus",
    "pending",
    "receivedBytes",
    "freeBytes",
    "temporaryBytes",
    "catalogBytes",
    "peakRSSBytes",
    "cpuSeconds",
    "previewRequests",
    "previewFailures",
    "dropped",
    "exportFailures",
    "cleanupFailures",
}


def process():
    # Never take the sample target from an OTLP record. Only the installed app
    # under this login can be profiled, even if a different process posts data.
    result = subprocess.run(  # noqa: S603
        ["/bin/ps", "-U", str(os.getuid()), "-o", "pid=,rss=,comm="],
        capture_output=True,
        text=True,
        check=True,
        timeout=15,
    )
    for line in result.stdout.splitlines():
        fields = line.split(None, 2)
        if len(fields) == 3 and fields[2] == str(APP):
            return int(fields[0]), int(fields[1]) * 1024
    return None, None


def decode(line, pid):
    resource = json.loads(line)["resourceMetrics"][0]
    attrs = {a["key"]: a["value"] for a in resource["resource"]["attributes"]}
    if (
        attrs["service.name"]["stringValue"] != "suwop"
        or int(attrs["process.pid"]["intValue"]) != pid
    ):
        return None
    values = {}
    for metric in resource["scopeMetrics"][0]["metrics"]:
        name = metric["name"].removeprefix("suwop.")
        if name not in METRICS:
            continue
        point = metric["gauge"]["dataPoints"][0]
        number = float(point.get("asDouble", 0))
        if not math.isfinite(number) or number < 0:
            return None
        values[name] = number
        values["at"] = int(point["timeUnixNano"]) / 1e9
    return values if {"at", "freeBytes", "cpuSeconds"} <= values.keys() else None


def latest(path, pid):
    try:
        stream = path.open("rb")
    except FileNotFoundError:
        return None
    with stream:
        stream.seek(max(0, os.fstat(stream.fileno()).st_size - 256 * 1024))
        for line in reversed(stream.read(256 * 1024).splitlines()):
            with contextlib.suppress(
                AttributeError,
                KeyError,
                TypeError,
                IndexError,
                ValueError,
                OverflowError,
                RecursionError,
            ):
                if item := decode(line, pid):
                    return item
    return None


def evaluate(previous, pid, metrics, now):
    """Use sample time for sustained load; never count sleep or stale intervals."""
    state = {
        "checked": now,
        "pid": pid,
        "alerts": [],
        "lastCapture": previous.get("lastCapture", 0),
    }
    alerts = state["alerts"]
    if not pid:
        return state
    if previous.get("pid") != pid or now - previous.get("checked", 0) > 100:
        previous = {}
    state["started"] = previous.get("started", now)
    if not metrics or not 0 <= now - metrics["at"] < 90:
        if now - state["started"] >= 90:
            alerts.append("telemetry_missing")
        return state
    state["metrics"] = metrics
    before = previous.get("metrics", {})
    elapsed = metrics["at"] - before.get("at", metrics["at"])
    if before and elapsed == 0:
        return {**previous, "checked": now}
    if 0 < elapsed <= 100 and "cpuSeconds" in before:
        cpu = 100 * (metrics["cpuSeconds"] - before["cpuSeconds"]) / elapsed
        state["cpuPercent"] = round(cpu, 2)
        if cpu >= CPU_LIMIT:
            state["hotSince"] = previous.get("hotSince", before["at"])
            if metrics["at"] - state["hotSince"] >= 300:
                alerts.append("high_cpu")
        # Fast failed requests may run entirely between ticks. Bridge the
        # one-minute retry backoff, but do not alert on an idle worker.
        retry = metrics.get("hintAttempts", 0) > before.get("hintAttempts", 0)
        active = metrics.get("active") or retry
        if active:
            state["lastAttempt"] = metrics["at"]
        elif metrics["at"] - previous.get("lastAttempt", -121) <= 120:
            state["lastAttempt"] = previous["lastAttempt"]
        if "lastAttempt" in state and all(
            metrics.get(k) == before.get(k) for k in ("hintSteps", "temporaryBytes")
        ):
            state["stuckSince"] = previous.get("stuckSince", before["at"])
            if active and metrics["at"] - state["stuckSince"] >= 900:
                alerts.append("matching_stalled")
        for key in ("exportFailures", "dropped", "cleanupFailures"):
            if metrics.get(key, 0) > before.get(key, 0):
                alerts.append(key)
    if metrics["freeBytes"] < 30 * GIB:
        alerts.append("low_disk")
    samples = [p for p in previous.get("window", []) if now - p[0] <= 900]
    samples.append(
        [
            metrics["at"],
            metrics.get("previewRequests", 0),
            metrics.get("previewFailures", 0),
            metrics.get("visited"),
            metrics.get("receivedBytes", 0),
        ]
    )
    state["window"] = samples[-64:]
    requests = samples[-1][1] - samples[0][1]
    if requests >= 100 and (samples[-1][2] - samples[0][2]) / requests > 0.01:
        alerts.append("preview_errors")
    return state


def symbols(raw):
    # Keep only symbol/image counts, excluding thread names, stack arguments,
    # source locations, memory addresses, paths and binary image inventory.
    rows = []
    summary = raw.partition("Sort by top of stack")[2].partition("Binary Images:")[0]
    for line in summary.splitlines():
        if match := re.fullmatch(r"\s*([^/\\\n]{1,250})  \(in ([\w.+-]+)\)\s+(\d+)\s*", line):
            rows.append({"symbol": match[1].strip(), "image": match[2], "samples": int(match[3])})
    return rows[:150]


def save(path, data):
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, allow_nan=False) + "\n")
    tmp.replace(path)


def capture(root, pid, now, alerts):
    if not pid or process()[0] != pid:
        return "target_changed"
    result = subprocess.run(  # noqa: S603
        ["/usr/bin/sample", str(pid), "5", "10", "-file", "/dev/stdout"],
        capture_output=True,
        text=True,
        errors="replace",
        timeout=65,
        check=False,
    )
    rows = symbols(result.stdout)
    if result.returncode or not rows:
        return "sample_failed"
    folder = root / "profiles"
    folder.mkdir(mode=0o700, exist_ok=True)
    path = folder / f"{int(now)}.json"
    save(path, {"at": now, "alerts": alerts, "profile": rows})
    for old in sorted(folder.glob("[0-9]*.json"))[:-5]:
        old.unlink()
    return path.name


def update(root, previous):
    pid, rss = process()
    metrics = latest(root / "metrics.jsonl", pid) if pid else None
    # A new sample can arrive during process lookup. Compare it against
    # the time after the read so an in-flight export never looks future-dated.
    now = time.time()
    state = evaluate(previous, pid, metrics, now)
    state["rssBytes"] = rss
    history = previous.get("events", [])
    event = {"at": now, "alerts": state["alerts"]}
    if state["alerts"] and now - state["lastCapture"] >= COOLDOWN:
        state["lastCapture"] = now
        try:
            event["capture"] = capture(root, pid, now, state["alerts"])
        except subprocess.TimeoutExpired:
            event["capture"] = "sample_timeout"
        except (OSError, subprocess.SubprocessError):
            event["capture"] = "sample_failed"
    if previous.get("alerts", []) != state["alerts"] or "capture" in event:
        history.append(event)
    state["events"] = history[-64:]
    save(root / "status.json", state)


def main():
    os.umask(0o077)
    path = ROOT / "status.json"
    previous = json.loads(path.read_text()) if path.exists() else {}
    if sys.argv[1:] == ["tick"]:
        update(ROOT, previous)
        return
    if sys.argv[1:] != ["status"]:
        sys.exit("Expected tick or status")
    if not previous:
        sys.exit("No monitor sample yet")
    window = previous.pop("window", [])
    if len(window) > 1:
        previous["intervalSeconds"] = round(window[-1][0] - window[0][0])
        previous["receivedDelta"] = window[-1][4] - window[0][4]
        if window[0][3] is not None and window[-1][3] is not None:
            previous["visitedDelta"] = window[-1][3] - window[0][3]
    previous["events"] = previous["events"][-5:]
    previous["ageSeconds"] = int(time.time() - previous["checked"])
    print(json.dumps(previous, indent=2))
    if previous["ageSeconds"] > 100 or previous["alerts"]:
        sys.exit(1)


if __name__ == "__main__":
    main()
