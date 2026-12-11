#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
    echo 'The catalog benchmark requires an Apple Silicon Mac.' >&2
    exit 2
fi
if command -v mise >/dev/null; then PATH="$(mise bin-paths | tr '\n' ':')$PATH"; fi
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export MACOSX_DEPLOYMENT_TARGET=14.0
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
export SUWOP_CATALOG_BENCH_RUNS="${SUWOP_CATALOG_BENCH_RUNS:-5}"
[[ "$SUWOP_CATALOG_BENCH_RUNS" =~ ^[1-9][0-9]*$ ]] || exit 2
mode="${1:-}"
case "$mode:$#" in
    :0|--rust-only:1)
        mkdir -p DerivedData/CatalogRoundtrip
        SUWOP_CATALOG_BENCH_DIR="$(mktemp -d "$PWD/DerivedData/CatalogRoundtrip/run.XXXXXXXX")"
        ;;
    --swift-only:2)
        SUWOP_CATALOG_BENCH_DIR="$(cd "$2" && pwd)"
        test -f "$SUWOP_CATALOG_BENCH_DIR/effect.json"
        ;;
    *)
        echo 'Usage: bash scripts/perf/catalog-roundtrip.sh [--rust-only | --swift-only ARTIFACT_DIR]' >&2
        exit 2
        ;;
esac
export SUWOP_CATALOG_BENCH_DIR
out="$SUWOP_CATALOG_BENCH_DIR"
echo "Catalog round-trip artifacts: $out"

record_load() {
    local load
    if load="$(sysctl -n vm.loadavg 2>&1)"; then
        printf 'vm.loadavg %s: %s\n' "$1" "$load"
    else
        printf 'vm.loadavg %s unavailable: %s\n' "$1" "$load"
        if load="$(LC_ALL=C uptime)"; then
            printf 'load averages (uptime) %s: %s\n' "$1" "${load##*load averages: }"
        fi
    fi
}

if [[ "$mode" != --swift-only ]]; then
    : > "$out/environment.txt"
fi
record_load start >> "$out/environment.txt"
if [[ "$mode" != --swift-only ]]; then
    {
        git rev-parse HEAD
        sw_vers
        system_profiler SPHardwareDataType | awk '/Chip:|Memory:|Model Identifier:/'
        rustc --version
    } >> "$out/environment.txt"
    cargo test --locked --release -p suwop-ffi --lib catalog_roundtrip::catalog_roundtrip \
        -- --exact --ignored --nocapture > "$out/rust.log" 2>&1 || { tail -40 "$out/rust.log"; exit 1; }
    rm -rf -- "$out"/rust-*-{false,true} "$out"/abi-*-{false,true}
fi
if [[ "$mode" != --rust-only ]]; then
    swiftc --version >> "$out/environment.txt"
    cargo build --locked --release -p suwop-ffi > "$out/swift-build.log" 2>&1 || { tail -40 "$out/swift-build.log"; exit 1; }
    # Build the checked-out shell against release Rust without replacing the shared XCFramework.
    swift_sources=()
    while IFS= read -r -d '' source; do swift_sources+=("$source"); done < <(find Sources/SuwopShell -name '*.swift' -print0)
    swiftc -O -whole-module-optimization -swift-version 6 -parse-as-library \
        -module-cache-path "$out/module-cache" -I Sources/CSuwop/include \
        "${swift_sources[@]}" scripts/perf/catalog-roundtrip.swift "$CARGO_TARGET_DIR/release/libsuwop_ffi.a" \
        -o "$out/catalog-roundtrip" >> "$out/swift-build.log" 2>&1 || { tail -40 "$out/swift-build.log"; exit 1; }
    : > "$out/swift.log"
    for ((run = 1; run <= SUWOP_CATALOG_BENCH_RUNS; run++)); do
        scratch="$(mktemp -d "$out/swift.XXXXXXXX")"
        cp "$out/seed/catalog.sqlite3" "$scratch/catalog.sqlite3"
        for phase in slices persist read; do
            "$out/catalog-roundtrip" "$phase" "$out" "$scratch" >> "$out/swift.log" 2>&1 || { tail -40 "$out/swift.log"; exit 1; }
        done
        rm -rf -- "$scratch"
    done
fi
record_load end >> "$out/environment.txt"

UV_CACHE_DIR="${UV_CACHE_DIR:-$out/uv-cache}" uv run --no-project python - "$out" <<'PY'
import collections
import pathlib
import statistics
import sys

root = pathlib.Path(sys.argv[1])
print((root / "environment.txt").read_text(), end="")
samples = collections.defaultdict(lambda: collections.defaultdict(list))
for log in (root / "rust.log", root / "swift.log"):
    if log.exists():
        for line in log.read_text().splitlines():
            if line.startswith("catalog,"):
                _, stage, unit, value = line.split(",")
                samples[stage][unit].append(float(value))
print("stage,median_cpu_ms,median_ms,max_peak_MiB,memory_metric,wall_runs,memory_runs")
for stage, by_unit in samples.items():
    times = by_unit["ms"]
    cpu = f'{statistics.median(by_unit["cpu_ms"]):.3f}' if by_unit["cpu_ms"] else ""
    timing = f"{stage},{cpu},{statistics.median(times):.3f}"
    for metric in ("rust_peak_bytes", "footprint_peak_bytes"):
        if peaks := by_unit.get(metric):
            print(f"{timing},{max(peaks) / 2**20:.3f},{metric},{len(times)},{len(peaks)}")
            break
    else:
        print(f"{timing},,,{len(times)},0")
PY
