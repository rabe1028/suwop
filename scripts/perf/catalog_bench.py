"""Run from the workspace root. Each sample starts a fresh process."""

import argparse
import json
import statistics
import subprocess

CORE_LIMITS = {"core_favorite_cpu_ms": 50, "index_checkpoint_cpu_ms": 30, "core_start_ms": 100}


def measure_core(sizes, device):
    medians = {}
    failed = False
    for size in sizes:
        rows = []
        for _ in range(5):
            row = sample(f"core:{size}", device)
            print(json.dumps(row), flush=True)
            if row["assets"] != size:
                raise SystemExit("wrong core fixture")
            rows.append(row)
        summary = {}
        for key in (*CORE_LIMITS, "core_start_asset_rows", "index_setup_cpu_ms"):
            values = [row[key] for row in rows]
            summary[key] = [statistics.median(values), min(values), max(values)]
        print(json.dumps({"assets": size, "median_min_max": summary}), flush=True)
        medians[size] = {key: summary[key][0] for key in CORE_LIMITS}
        failed |= summary["core_start_asset_rows"][2] != 0
        if size == 100000:
            failed |= any(medians[size][key] > limit for key, limit in CORE_LIMITS.items())
    if len(medians) == 2:
        ratios = {
            key: medians[100000][key] / medians[10000][key]
            for key in ("core_favorite_cpu_ms", "index_checkpoint_cpu_ms")
        }
        print(json.dumps({"ratio_100k_10k": ratios}), flush=True)
        failed |= max(ratios.values()) > 1.5
    if failed:
        raise SystemExit("core budget exceeded")


def sample(size, device, *, probe=False):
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
                json.dumps({"SUWOP_QUERY_PROBE" if probe else "SUWOP_CATALOG_BENCH": str(size)}),
                "jp.rabe1028.suwop.gallery-performance",
            ],
            text=True,
            timeout=180,
        )
        if probe:
            print(result, flush=True)
            if "SUWOP_QUERIES_OK" not in result:
                raise SystemExit("Swift query probe failed")
            return None
        return json.loads(result.split("SUWOP_RESULT=")[1].splitlines()[0])["value"]
    return json.loads(subprocess.check_output(["target/release/catalog_bench", str(size)]))  # noqa: S603, S607


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--device", help="UDID of a device with the perf host installed")
    parser.add_argument("--size", type=int, choices=(10000, 25000, 50000, 100000))
    parser.add_argument(
        "--core", action="store_true", help="measure switched core through action 246"
    )
    parser.add_argument("--refresh", action="store_true", help="measure 100k Immich refresh on Mac")
    args = parser.parse_args()
    if args.refresh:
        from scripts.perf.refresh import measure

        return measure()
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
    sizes = (args.size,) if args.size else (10000, 100000)
    if args.core:
        return measure_core(sizes, args.device)
    for size in sizes:
        if args.device:
            sample(size, args.device, probe=True)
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
            "photo_detail_p95_ms",
            "viewer_page_p95_ms",
            "viewer_place_p95_ms",
            "albums_p95_ms",
            "picker_layout_p95_ms",
            "text_layout_p95_ms",
            "kana_layout_p95_ms",
            "phrase_layout_p95_ms",
            "year_layout_p95_ms",
            "library_outline_p95_ms",
            "search_outline_p95_ms",
            "semantic_hits_p95_ms",
            "semantic_hits_in_year_p95_ms",
            "organization_places_p95_ms",
            "receipts_p95_ms",
            "stage_p95_ms",
            "recover_open_ms",
            "zone_change_ms",
            "generation_s",
            "ingest_s",
            "reingest_s",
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
                summary["photo_detail_p95_ms"][0] > 5
                or summary["viewer_page_p95_ms"][0] > 5
                or summary["albums_p95_ms"][0] > 10
                or summary["organization_places_p95_ms"][0] > 80
                or summary["text_layout_p95_ms"][0] > 150
                or summary["stage_p95_ms"][0] > 20
                or summary["recover_open_ms"][0] > 50
                or summary["ingest_s"][0] > 10
                or summary["peak_delta_bytes"][0] > 64 * 1024**2
                or summary["favorite_p95_ms"][0] > 15
            )
        ):
            raise SystemExit("phone budget exceeded")


if __name__ == "__main__":
    main()
