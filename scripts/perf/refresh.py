"""100k Immich metadata pages through the release Crux refresh on macOS."""

import ctypes
import json
import os
import shutil
import sqlite3
import statistics
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path


class Immich(BaseHTTPRequestHandler):
    changes = 0

    def log_message(self, *_args):
        pass

    def do_POST(self):
        if self.path != "/api/search/metadata":
            self.send_error(404)
            return
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        start = int(request.get("cursor", 0))
        end = min(start + request["size"], 100000)
        items = [
            {
                "id": f"11111111-1111-4111-8111-{i:012}",
                "ownerId": "22222222-2222-4222-8222-222222222222",
                "type": "IMAGE",
                "originalFileName": f"fixture-{i}.jpg",
                "checksum": f"{i + 1:040x}",
                "fileCreatedAt": "2025-01-01T00:00:00Z",
                "fileModifiedAt": "2025-01-01T00:00:00Z",
                "updatedAt": "2025-01-02T00:00:00Z" if i < self.changes else "2025-01-01T00:00:00Z",
                "isFavorite": i < self.changes,
                "isOffline": False,
                "isTrashed": False,
                "visibility": "timeline",
                "isEdited": False,
                "isExternal": False,
                "stack": None,
                "exifInfo": {"fileSizeInByte": 123456},
            }
            for i in range(start, end)
        ]
        cursor = str(end) if end < 100000 else None
        data = json.dumps({"assets": {"items": items, "nextCursor": cursor}}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def usage(pid):
    lib = ctypes.CDLL(None)
    info = (ctypes.c_uint64 * 37)()
    timebase = (ctypes.c_uint32 * 2)()
    if lib.proc_pid_rusage(pid, 4, info) or lib.mach_timebase_info(timebase):
        raise RuntimeError("Darwin rusage_info_v4 unavailable")
    return info[9], info[30], (info[2] + info[3]) * timebase[0] / timebase[1] / 1e9


def sample(binary, port, root, changes):
    Immich.changes = changes
    env = dict(os.environ, SUWOP_REFRESH_ROOT=str(root), SUWOP_REFRESH_PORT=str(port))
    cmd = [binary, "--ignored", "--exact", "workflow::refresh_probe", "--nocapture"]
    with subprocess.Popen(  # noqa: S603
        cmd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as proc:

        def wait_for(mark):
            for line in proc.stdout:
                if line.strip() == mark:
                    return usage(proc.pid)
            raise RuntimeError(f"missing {mark}")

        def resume():
            proc.stdin.write("\n")
            proc.stdin.flush()

        baseline, _, start = wait_for("READY")
        wal_path = root / "catalog.sqlite3-wal"
        initial_wal = wal_path.stat().st_size
        resume()
        _, peak, end = wait_for("DONE")
        wal = wal_path.stat().st_size - initial_wal
        resume()
        if proc.wait():
            raise RuntimeError("refresh probe failed")
    with sqlite3.connect(root / "catalog.sqlite3") as db:
        if db.execute("SELECT count(*),sum(is_favorite) FROM asset").fetchone() != (
            100000,
            changes,
        ):
            raise RuntimeError("wrong inventory")
    db.close()
    return {
        "peak_delta_mib": (peak - baseline) / 2**20,
        "cpu_s": end - start,
        "wal_mib": wal / 2**20,
    }


def measure():
    build = subprocess.check_output(
        [  # noqa: S607
            "cargo",
            "test",
            "--locked",
            "--release",
            "-p",
            "suwop-core",
            "--test",
            "suite",
            "--no-run",
            "--message-format=json-render-diagnostics",
        ],
        text=True,
    )
    binary = next(
        row["executable"]
        for row in map(json.loads, build.splitlines())
        if row.get("executable") and row["target"]["name"] == "suite"
    )
    with tempfile.TemporaryDirectory() as tmp, HTTPServer(("127.0.0.1", 0), Immich) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        seed = Path(tmp) / "seed"
        port = server.server_port
        print("seed", sample(binary, port, seed, 0), flush=True)
        failed = False
        for changes in (0, 100):
            rows = []
            for _ in range(5):
                with tempfile.TemporaryDirectory(dir=tmp) as run:
                    root = Path(run)
                    shutil.copyfile(seed / "catalog.sqlite3", root / "catalog.sqlite3")
                    row = sample(binary, port, root, changes)
                    print(json.dumps({"changes": changes, **row}), flush=True)
                    rows.append(row)
            summary = {}
            for key in rows[0]:
                values = [r[key] for r in rows]
                summary[key] = [statistics.median(values), min(values), max(values)]
            print(json.dumps({"changes": changes, "median_min_max": summary}), flush=True)
            failed |= (
                summary["peak_delta_mib"][0] > 64
                or summary["cpu_s"][0] > 4
                or (not changes and summary["wal_mib"][0] > 5)
            )
        server.shutdown()
        if failed:
            raise SystemExit("refresh budget exceeded")
