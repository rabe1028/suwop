"""Run from the workspace root. Each sample starts a fresh process."""

import argparse
import json
import statistics
import subprocess


def sample(size, device):
    if device:
        result = subprocess.check_output(  # noqa: S603
            [  # noqa: S607
                "xcrun",
                "devicectl",
                "device",
                "process",
                "launch",
                "--device",
                device,
                "--console",
                "--terminate-existing",
                "--environment-variables",
                json.dumps({"SUWOP_CATALOG_BENCH": str(size)}),
                "jp.rabe1028.suwop.gallery-performance",
            ],
            text=True,
            timeout=180,
        )
        return json.loads(result.split("SUWOP_RESULT=")[1].splitlines()[0])["value"]
    return json.loads(subprocess.check_output(["target/release/catalog_bench", str(size)]))  # noqa: S603, S607


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--device", help="UDID of a device with the perf host installed")
    parser.add_argument("--size", type=int, choices=(10000, 100000))
    args = parser.parse_args()
    if not args.device:
        subprocess.run(
            [  # noqa: S607
                "cargo",
                "build",
                "--locked",
                "--release",
                "-p",
                "suwop-ffi",
                "--features",
                "test-support",
                "--bin",
                "catalog_bench",
            ],
            check=True,
        )
    for size in (args.size,) if args.size else (10000, 100000):
        rows = []
        for _ in range(5):
            row = sample(size, args.device)
            print(json.dumps(row), flush=True)
            if (
                row["assets"] != size
                or not row["integrity"]
                or not row["rebuild"]
                or row["largest_closure"] > 5000
            ):
                raise SystemExit("catalog verification failed")
            rows.append(row)
        summary = {}
        for key in (
            "stage_p95_ms",
            "recover_open_ms",
            "ingest_s",
            "peak_delta_bytes",
            "favorite_p50_ms",
            "favorite_p95_ms",
            "largest_closure",
        ):
            values = [row[key] for row in rows]
            summary[key] = [statistics.median(values), min(values), max(values)]
        print(json.dumps({"assets": size, "median_min_max": summary}), flush=True)
        if (
            args.device
            and size == 100000
            and (
                summary["stage_p95_ms"][0] > 20
                or summary["recover_open_ms"][0] > 50
                or summary["ingest_s"][0] > 10
                or summary["peak_delta_bytes"][0] > 64 * 1024**2
                or summary["favorite_p95_ms"][0] > 15
            )
        ):
            raise SystemExit("phone budget exceeded")


if __name__ == "__main__":
    main()
