"""Manage the pinned VRT environment and screenshot manifest."""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CONFIG = json.loads((ROOT / "VRT/environment.json").read_text())
BASELINES = ROOT / "VRT/Baselines"
SCREENS = {
    "semantic-search",
    "semantic-search-paused-large-text",
    "immich-archive-confirmation",
    "immich-archive-confirmation-large-text",
    "immich-archive-empty",
    "immich-archive-applied",
    "immich-archive-unknown",
    "immich-visibility-lock-confirmation",
    "immich-visibility-lock-confirmation-large-text",
    "immich-visibility-destinations",
    "immich-visibility-unknown",
    "immich-visibility-unsupported",
    "immich-selected-observation",
    "immich-selected-observation-large-text",
    "immich-locked-form",
    "immich-locked-open",
    "immich-locked-preview",
    "immich-locked-large-text",
    "protected-photos-locked",
    "protected-photos-open",
    "protected-photos-open-large-text",
    "apple-trash-guidance",
    "apple-trash-pending",
    "apple-trash-pending-large-text",
    "apple-visibility-unknown",
    "apple-visibility-observed-large-text",
    "gallery-empty",
    "gallery-empty-dark",
    "gallery-empty-large-text",
    "gallery",
    "gallery-dark",
    "selection",
    "viewer",
    "viewer-video",
    "viewer-processing",
    "viewer-processing-large-text",
    "viewer-processing-long",
    "viewer-processing-long-large-text",
    "photo-info",
    "albums",
    "connection",
    "transfers",
    "trash-empty",
    "trash-cached",
    "trash-pending",
    "editor",
    "editor-large-text",
    "editor-large-text-bottom",
    "editor-adjusted",
    "edit-copy",
    "edit-copy-dark",
    "edit-copy-large-text",
    "edit-paste-pending",
    "edit-paste-pending-large-text",
}


def hashes():
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in BASELINES.glob("*.png")}


def owned_device_name():
    return "Suwop VRT " + hashlib.sha256(str(ROOT).encode()).hexdigest()[:12]


def device(name=None):
    inventory = json.load(sys.stdin)
    runtime = next((r for r in inventory["runtimes"] if r["identifier"] == CONFIG["runtime"]), None)
    if (
        not runtime
        or not runtime["isAvailable"]
        or runtime["version"] != CONFIG["runtime_version"]
        or runtime["buildversion"] != CONFIG["runtime_build"]
    ):
        raise SystemExit("Pinned iOS runtime missing or changed. No comparison was run.")
    name = name or owned_device_name()
    owned = [d for d in inventory["devices"].get(CONFIG["runtime"], []) if d["name"] == name]
    if len(owned) > 1:
        raise SystemExit("Duplicate VRT simulators; resolve before running.")
    if owned and (
        not owned[0]["isAvailable"] or owned[0]["deviceTypeIdentifier"] != CONFIG["device"]
    ):
        raise SystemExit("Owned simulator no longer matches the pinned device.")
    print(owned[0]["udid"] if owned else "")


def require_stopped_device(udid):
    devices = json.load(sys.stdin)["devices"]
    matching = [device for group in devices.values() for device in group if device["udid"] == udid]
    if len(matching) != 1 or matching[0]["state"] != "Shutdown":
        raise SystemExit("The owned simulator is not confirmed shut down.")


def data_path(udid):
    devices = json.load(sys.stdin)["devices"]
    matching = [device for group in devices.values() for device in group if device["udid"] == udid]
    if len(matching) != 1 or not matching[0].get("dataPath"):
        raise SystemExit("The owned simulator's data path is unavailable.")
    print(matching[0]["dataPath"])


def bounded_simctl(seconds, command, *arguments):
    # xcrun execs simctl. Keep it in the VRT group for forced cancellation.
    try:
        return subprocess.run(  # noqa: S603 - fixed tool, argv from the VRT driver
            ["xcrun", "simctl", command, *arguments],  # noqa: S607 - same Xcode selection as vrt.sh
            check=False,
            timeout=int(seconds),
        ).returncode
    except subprocess.TimeoutExpired:
        print(f"simctl {command} timed out after {seconds}s.", file=sys.stderr)
        return 124


def finish(artifacts, record, passed, udid):
    stages = []
    for line in (artifacts / "stages.tsv").read_text().splitlines():
        stage, elapsed, code = line.split("\t")
        stages.append({"stage": stage, "seconds": int(elapsed), "exit_code": int(code)})
    report = {
        "environment": CONFIG,
        "simulator": udid,
        "record": record == "1",
        "stages": stages,
        "passed": passed == "1",
        "baseline_sha256": hashes(),
    }
    (artifacts / "report.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    args = sys.argv[1:]
    operation = args[0]
    if operation == "config":
        print(CONFIG[args[1]])
    elif operation == "name":
        print(owned_device_name())
    elif operation == "worker-name":
        print(owned_device_name() + " worker 2")
    elif operation == "device":
        device(*args[1:])
    elif operation == "require-stopped-device":
        require_stopped_device(args[1])
    elif operation == "data-path":
        data_path(args[1])
    elif operation == "bounded-simctl":
        sys.exit(bounded_simctl(*args[1:]))
    elif operation == "baseline-check":
        if set(hashes()) != {name + ".png" for name in SCREENS}:
            raise SystemExit("Missing or unexpected baselines. Review and record explicitly.")
    elif operation == "hashes":
        print(json.dumps(hashes(), sort_keys=True))
    elif operation == "coverage":
        actual = {p.name.removesuffix("-actual.png") for p in Path(args[1]).glob("*-actual.png")}
        if actual != SCREENS:
            raise SystemExit(f"Incomplete screenshot coverage: {actual ^ SCREENS}")
    elif operation == "report":
        finish(Path(args[1]), *args[2:])
    else:
        raise SystemExit("Unknown VRT manifest operation")
