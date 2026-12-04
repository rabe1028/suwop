#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
if command -v mise > /dev/null; then PATH="$(mise bin-paths | tr '\n' ':')$PATH"; fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
    echo 'VRT requires an Apple Silicon Mac.' >&2
    exit 1
fi
RECORD=0
CAPTURE=0
LANE=""
if [[ "${1:-}" == --record && $# == 1 ]]; then RECORD=1
elif [[ "${1:-}" == --capture && $# == 1 ]]; then CAPTURE=1
elif [[ "${1:-}" == --ci-lane && $# == 2 ]]; then
    case "$2" in host-snapshots|ui-[1-9]) LANE="$2" ;; *) echo 'Unknown CI VRT lane' >&2; exit 1 ;; esac
elif [[ $# != 0 ]]; then echo 'Usage: vrt.sh [--record|--capture|--ci-lane host-snapshots|ui-N]' >&2; exit 1
fi
if [[ ( "$RECORD" == 1 || "$CAPTURE" == 1 ) && -n "${CI:-}" ]]; then
    echo 'Baseline recording and incomplete-baseline capture are forbidden in CI.' >&2
    exit 1
fi
if [[ -n "${SUWOP_VRT_UI_PLAN:-}" && -z "$LANE" ]]; then
    echo 'The audited UI plan requires a CI VRT lane.' >&2
    exit 1
fi
if [[ -n "$LANE" ]]; then uv run --no-project python scripts/vrt_lanes.py ui-plan-check; fi
mkdir -p DerivedData
# Atomic, per-checkout lock prevents simultaneous builds/profile changes. A stale lock fails visibly.
mkdir DerivedData/VRT.lock || { echo 'Another VRT run owns DerivedData/VRT.lock.' >&2; exit 1; }
trap 'rmdir DerivedData/VRT.lock' EXIT
CONFIG_COMMAND=config
if [[ -z "$LANE" ]]; then CONFIG_COMMAND=local-config; fi
config() { uv run --no-project python scripts/vrt.py "$CONFIG_COMMAND" "$1"; }
XCODE_VERSION="$(config xcode)"
XCODE_BUILD="$(config xcode_build)"
SIMSLIM_VERSION="$(config simslim)"
EXPECTED_XCODE="$(printf 'Xcode %s\nBuild version %s' "$XCODE_VERSION" "$XCODE_BUILD")"
if [[ "$(xcodebuild -version)" != "$EXPECTED_XCODE" ]]; then
    printf 'Select Xcode %s (%s) with DEVELOPER_DIR.\n' "$XCODE_VERSION" "$XCODE_BUILD" >&2
    exit 1
fi
if [[ "$(simslim --version)" != "simslim $SIMSLIM_VERSION" ]]; then
    echo 'Run make setup-vrt to install the pinned simslim.' >&2
    exit 1
fi
if [[ "$RECORD" == 0 && "$CAPTURE" == 0 ]]; then uv run --no-project python scripts/vrt.py baseline-check; fi
WORKER_COUNT=1
WORKER_PREFIX=host
case "$LANE" in
    host-snapshots) WORKER_COUNT="${SUWOP_VRT_HOST_WORKERS:-1}" ;;
    ui-*) WORKER_COUNT="${SUWOP_VRT_UI_WORKERS:-1}"; WORKER_PREFIX=ui ;;
esac
case "$WORKER_COUNT" in
    1|2) ;;
    *) echo "VRT worker count for $LANE must be 1 or 2." >&2; exit 1 ;;
esac
SECOND_DEVICE=""
SECOND_DEVICE_NAME=""
SECOND_CREATE_PENDING=0
FIRST_WORKER_PID=""
SECOND_WORKER_PID=""
SIMULATORS="$(xcrun simctl list --json)"
UDID="$(uv run --no-project python scripts/vrt.py device <<< "$SIMULATORS")"
if [[ -z "$UDID" ]]; then
    UDID="$(xcrun simctl create "$(uv run --no-project python scripts/vrt.py name)" "$(config device)" "$(config runtime)")"
fi
ARTIFACTS="$PWD/DerivedData/VRTArtifacts/$(date -u +%Y%m%dT%H%M%SZ)-$$"
mkdir -p "$ARTIFACTS" VRT/Baselines
touch "$ARTIFACTS/stages.tsv"
BEFORE="$(uv run --no-project python scripts/vrt.py hashes)"
PASSED=0
wait_for_worker_group() {
    local process=$1
    for _ in 1 2 3 4 5; do
        if ! kill -0 -- "-$process" 2>/dev/null; then return 0; fi
        sleep 0.2 || true
    done
    ! kill -0 -- "-$process" 2>/dev/null
}
stop_worker() {
    local process=$1
    [[ -n "$process" ]] || return 0
    # The group's children may outlive its leader.
    kill -TERM -- "-$process" 2>/dev/null || true
    if wait_for_worker_group "$process"; then return 0; fi
    kill -KILL -- "-$process" 2>/dev/null || true
    if ! wait_for_worker_group "$process"; then
        echo 'A VRT worker process group is still running.' >&2
        return 1
    fi
}
report_result() {
    if [[ -n "$LANE" ]]; then
        uv run --no-project python scripts/vrt_lanes.py report "$ARTIFACTS" "$LANE" "$1" "$PASSED"
    else
        uv run --no-project python scripts/vrt.py report "$ARTIFACTS" "$RECORD" "$PASSED" "$UDID"
    fi
}
bounded_simctl() { uv run --no-project python scripts/vrt.py bounded-simctl "$@"; }
remove_second_device() (
    trap '' INT TERM
    local label=$1
    bounded_simctl 5 shutdown "$SECOND_DEVICE" > "$ARTIFACTS/$label-shutdown.log" 2>&1 || true
    bounded_simctl 5 delete "$SECOND_DEVICE" > "$ARTIFACTS/$label-delete.log" 2>&1
)
confirm_primary_shutdown() {
    bounded_simctl 5 list devices --json |
        uv run --no-project python scripts/vrt.py require-stopped-device "$UDID"
}
retry_primary_shutdown() {
    local deadline=$((SECONDS + 20))
    [[ "$cleanup_interrupt" == 0 ]] || return 1
    if bounded_simctl 5 shutdown "$UDID"; then
        [[ "$cleanup_interrupt" == 0 ]]
        return
    fi
    # The daemon may still be handling the first shutdown request.
    while [[ "$cleanup_interrupt" == 0 && "$SECONDS" -lt "$deadline" ]]; do
        if confirm_primary_shutdown; then
            [[ "$cleanup_interrupt" == 0 ]]
            return
        fi
        if [[ "$cleanup_interrupt" == 0 && "$SECONDS" -lt "$deadline" ]]; then sleep 1; fi
    done
    return 1
}
teardown_devices() (
    # Preserve cleanup across group cancellation, including direct Make runs.
    # Each simctl command has its own deadline so later cleanup still runs.
    trap '' INT TERM
    local status=0 primary_status=0
    if ! bounded_simctl 5 shutdown "$UDID" > "$ARTIFACTS/shutdown.log" 2>&1; then
        if ! confirm_primary_shutdown >> "$ARTIFACTS/shutdown.log" 2>&1; then primary_status=2; fi
    fi
    if [[ -z "$SECOND_DEVICE" && -n "$SECOND_DEVICE_NAME" ]]; then
        # Recover a device that was created before its UUID was assigned.
        if ! SECOND_DEVICE="$(
            {
                bounded_simctl 5 list --json |
                    uv run --no-project python scripts/vrt.py device "$SECOND_DEVICE_NAME"
            } 2> "$ARTIFACTS/second-lookup.log"
        )"; then
            status=1
        fi
        if [[ -z "$SECOND_DEVICE" && "$SECOND_CREATE_PENDING" == 1 ]]; then
            echo 'Second VRT simulator creation could not be confirmed.' >&2
            status=1
        fi
    fi
    if [[ -n "$SECOND_DEVICE" ]] && ! remove_second_device second; then
        status=1
    fi
    # Status 2 means only the primary is still unconfirmed.
    if [[ "$status" != 0 ]]; then
        if [[ "$primary_status" != 0 ]]; then
            echo 'VRT simulator shutdown failed; inspect shutdown.log.' >&2
        fi
        return "$status"
    fi
    return "$primary_status"
)
cleanup() {
    local status=$? cleanup_interrupt=0 workers_stopped=1 teardown_status=0
    if [[ "$status" == 130 || "$status" == 143 ]]; then cleanup_interrupt=$status; fi
    trap 'cleanup_interrupt=130' INT
    trap 'cleanup_interrupt=143' TERM
    stop_worker "$FIRST_WORKER_PID" || workers_stopped=0
    stop_worker "$SECOND_WORKER_PID" || workers_stopped=0
    teardown_devices || teardown_status=$?
    if [[ "$teardown_status" == 2 ]]; then
        # Retry in the parent so its signal trap can stop recovery between short calls.
        if [[ "$workers_stopped" == 1 ]] &&
            retry_primary_shutdown >> "$ARTIFACTS/shutdown.log" 2>&1; then
            teardown_status=0
        else
            echo 'VRT simulator shutdown failed; inspect shutdown.log.' >&2
        fi
    fi
    if [[ "$teardown_status" != 0 || "$workers_stopped" != 1 ]]; then
        status=1
        PASSED=0
    elif [[ "$LANE" == host-snapshots && -n "${GITHUB_OUTPUT:-}" ]]; then
        if ! printf 'simulators-stopped=true\n' >> "$GITHUB_OUTPUT"; then
            status=1
            PASSED=0
        fi
    fi
    echo "VRT artifacts: $ARTIFACTS"
    # The receipt reads the checkout's baselines; keep the lock until it is final.
    if [[ "$cleanup_interrupt" == 0 ]]; then report_result "$status" || status=1; fi
    trap '' INT TERM
    if [[ "$cleanup_interrupt" != 0 ]]; then
        status=$cleanup_interrupt
        PASSED=0
        report_result "$status" || true
    fi
    if ! rmdir DerivedData/VRT.lock; then
        if [[ "$cleanup_interrupt" == 0 ]]; then status=1; fi
        PASSED=0
        report_result "$status" || true
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
stage() {
    local label=$1 started=$SECONDS status=0
    shift
    echo "VRT: $label"
    "$@" > "$ARTIFACTS/$label.log" 2>&1 || status=$?
    printf '%s\t%s\t%s\n' "$label" "$((SECONDS - started))" "$status" >> "$ARTIFACTS/stages.tsv"
    if [[ "$status" != 0 ]]; then
        tail -100 "$ARTIFACTS/$label.log"
        if [[ "$label" == compare ]]; then
            uv run --no-project python scripts/vrt_lanes.py compare-failure "$ARTIFACTS" "$LANE" \
                2> "$ARTIFACTS/compare-failure.log" ||
                echo 'VRT: Failed XCTest identifiers unavailable.'
        fi
        return "$status"
    fi
}
if [[ -n "$LANE" ]]; then stage begin uv run --no-project python scripts/vrt_lanes.py begin "$ARTIFACTS"; fi
wait_for_workers() {
    local status=0
    # Leave undrained groups for the EXIT trap instead of waiting on the next worker.
    wait "$FIRST_WORKER_PID" || status=$?
    if ! stop_worker "$FIRST_WORKER_PID"; then return "$((status == 0 ? 1 : status))"; fi
    FIRST_WORKER_PID=""
    wait "$SECOND_WORKER_PID" || status=$?
    if ! stop_worker "$SECOND_WORKER_PID"; then return "$((status == 0 ? 1 : status))"; fi
    SECOND_WORKER_PID=""
    return "$status"
}
begin_worker_launch() {
    # A signal may arrive between a fork and the assignment from $!.
    # Let both assignments complete so the EXIT trap can stop each group.
    WORKER_INTERRUPT=0
    trap 'WORKER_INTERRUPT=130' INT
    trap 'WORKER_INTERRUPT=143' TERM
    set -m
}
finish_worker_launch() {
    set +m
    trap 'exit 130' INT
    trap 'exit 143' TERM
    if [[ "$WORKER_INTERRUPT" != 0 ]]; then exit "$WORKER_INTERRUPT"; fi
}
boot_workers() {
    SECOND_DEVICE_NAME="$(uv run --no-project python scripts/vrt.py worker-name)" || return
    SECOND_DEVICE="$(uv run --no-project python scripts/vrt.py device "$SECOND_DEVICE_NAME" <<< "$SIMULATORS")" || return
    if [[ -n "$SECOND_DEVICE" ]]; then
        # A prior interrupted lane may have left its owned worker installed.
        if ! remove_second_device second-reclaim; then
            echo 'Could not reclaim the second VRT simulator; inspect second-reclaim-delete.log.' >&2
            return 1
        fi
        SECOND_DEVICE=""
    fi
    SECOND_CREATE_PENDING=1
    # Keep simctl alive through cancellation to learn the UUID before cleanup.
    SECOND_DEVICE="$(
        trap '' INT TERM
        bounded_simctl 25 create "$SECOND_DEVICE_NAME" "$(config device)" "$(config runtime)"
    )" || return
    SECOND_CREATE_PENDING=0
    begin_worker_launch
    simslim on "$UDID" --profile VRT/simslim.json &
    FIRST_WORKER_PID=$!
    simslim on "$SECOND_DEVICE" --profile VRT/simslim.json &
    SECOND_WORKER_PID=$!
    finish_worker_launch
    wait_for_workers
}
verify_profiles() {
    simslim verify "$UDID" --profile VRT/simslim.json --json || return
    simslim verify "$SECOND_DEVICE" --profile VRT/simslim.json --json > "$ARTIFACTS/second-profile.json"
}
if [[ "$WORKER_COUNT" == 2 ]]; then
    stage slim boot_workers
    stage verify-profile verify_profiles
    simslim measure "$SECOND_DEVICE" --json > "$ARTIFACTS/second-memory.json"
else
    stage slim simslim on "$UDID" --profile VRT/simslim.json
    stage verify-profile simslim verify "$UDID" --profile VRT/simslim.json --json
fi
stage memory simslim measure "$UDID" --json
lane_products() {
    # CI builds simulator products once for every lane; a local lane builds its own.
    if [[ -z "${SUWOP_SIMULATOR_PRODUCTS:-}" ]]; then
        SUWOP_SIMULATOR_PRODUCTS="$PWD/DerivedData/SimulatorProducts/$(basename "$ARTIFACTS")"
        bash scripts/simulator-products.sh "$SUWOP_SIMULATOR_PRODUCTS"
    fi
    uv run --no-project python scripts/simulator_products.py prepare-vrt \
        "$SUWOP_SIMULATOR_PRODUCTS" "$ARTIFACTS" > "$ARTIFACTS/xctestrun.txt"
}
if [[ -n "$LANE" ]]; then
    stage products lane_products
    ARGS=(
        -xctestrun "$(cat "$ARTIFACTS/xctestrun.txt")"
        -destination "platform=iOS Simulator,id=$UDID"
        -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1
    )
else
    stage rust-simulator bash scripts/build-rust-apple.sh --simulator
    stage project xcodegen generate
    ARGS=(
        -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages"
        -project Suwop.xcodeproj -scheme SuwopVRT
        -destination "platform=iOS Simulator,id=$UDID" -derivedDataPath DerivedData/VRT
        -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1
        -testLanguage ja -testRegion JP CODE_SIGNING_ALLOWED=NO
        "SUWOP_VRT_RECORD=$RECORD" "SUWOP_VRT_BASELINES=$PWD/VRT/Baselines"
        "SUWOP_VRT_ARTIFACTS=$ARTIFACTS"
    )
    stage build xcodebuild "${ARGS[@]}" build-for-testing
fi
run_worker() {
    local worker=$1 device=$2 run=$3 selected
    local only=()
    test -s "$worker/only-testing.txt" || return
    while IFS= read -r selected; do only+=("-only-testing:$selected"); done < "$worker/only-testing.txt"
    exec xcodebuild -xctestrun "$run" \
        -destination "platform=iOS Simulator,id=$device" -derivedDataPath "$PWD/DerivedData/VRTWorkers/${worker##*/}" \
        -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1 \
        "${only[@]}" -resultBundlePath "$worker/Tests.xcresult" test-without-building
}
compare_workers() {
    local first="$ARTIFACTS/$WORKER_PREFIX-worker-1" second="$ARTIFACTS/$WORKER_PREFIX-worker-2"
    local primary_run secondary_run
    primary_run="$(cat "$ARTIFACTS/xctestrun.txt")" || return
    secondary_run="$(uv run --no-project python scripts/simulator_products.py prepare-vrt \
        "$SUWOP_SIMULATOR_PRODUCTS" "$second" "$WORKER_PREFIX-worker-2.xctestrun")" || return
    begin_worker_launch
    run_worker "$first" "$UDID" "$primary_run" > "$first/compare.log" 2>&1 &
    FIRST_WORKER_PID=$!
    run_worker "$second" "$SECOND_DEVICE" "$secondary_run" > "$second/compare.log" 2>&1 &
    SECOND_WORKER_PID=$!
    finish_worker_launch
    local status=0
    wait_for_workers || status=$?
    if [[ "$status" != 0 ]]; then
        tail -30 "$first/compare.log" "$second/compare.log"
    elif [[ "$WORKER_PREFIX" == ui ]]; then
        # Keep the documented duration refresh usable with the lane-level log.
        awk '/^Test Case .* passed \([0-9.]+ seconds\)\./' "$first/compare.log" "$second/compare.log"
    fi
    return "$status"
}
collect_workers() {
    local query=$1 name=$2 worker
    for worker in "$ARTIFACTS/$WORKER_PREFIX-worker-1" "$ARTIFACTS/$WORKER_PREFIX-worker-2"; do
        xcrun xcresulttool get test-results "$query" --path "$worker/Tests.xcresult" --compact > "$worker/$name" || return
    done
}
if [[ -n "$LANE" ]]; then
    ENUMERATION_ARGS=("${ARGS[@]}")
    # The host lane still enumerates the full plan for the aggregate coverage check.
    if [[ "$LANE" != "host-snapshots" ]]; then ENUMERATION_ARGS+=(-only-testing:SuwopVRTUI); fi
    stage enumerate xcodebuild "${ENUMERATION_ARGS[@]}" test-without-building -enumerate-tests \
        -test-enumeration-style flat -test-enumeration-format json \
        -test-enumeration-output-path "$ARTIFACTS/registered-raw.json"
    stage inventory uv run --no-project python scripts/vrt_lanes.py inventory \
        "$ARTIFACTS/registered-raw.json" "$ARTIFACTS/registered-tests.json" "$LANE"
    # UI lanes enumerate the entire UI target; organization/selection classes each have one
    # explicit owner and remaining tests balance deterministically by duration.
    if [[ "$WORKER_COUNT" == 2 ]]; then
        stage select uv run --no-project python scripts/vrt_lanes.py select-workers "$ARTIFACTS" "$LANE"
        stage compare compare_workers
    else
        stage select uv run --no-project python scripts/vrt_lanes.py select "$ARTIFACTS" "$LANE"
        ONLY=()
        while IFS= read -r selected; do ONLY+=("-only-testing:$selected"); done < "$ARTIFACTS/only-testing.txt"
        stage compare xcodebuild "${ARGS[@]}" "${ONLY[@]}" \
            -resultBundlePath "$ARTIFACTS/Tests.xcresult" test-without-building
    fi
else
    stage compare xcodebuild "${ARGS[@]}" -resultBundlePath "$ARTIFACTS/Tests.xcresult" test-without-building
fi
if [[ -n "$LANE" ]]; then
    if [[ "$WORKER_COUNT" == 2 ]]; then
        stage test-inventory collect_workers tests test-inventory.log
        stage test-summary collect_workers summary test-summary.log
    else
        stage test-inventory xcrun xcresulttool get test-results tests --path "$ARTIFACTS/Tests.xcresult" --compact
        stage test-summary xcrun xcresulttool get test-results summary --path "$ARTIFACTS/Tests.xcresult" --compact
    fi
    stage lane-validation uv run --no-project python scripts/vrt_lanes.py validate "$ARTIFACTS" "$LANE"
else
    uv run --no-project python scripts/vrt.py coverage "$ARTIFACTS"
fi
if [[ "$RECORD" == 0 && "$(uv run --no-project python scripts/vrt.py hashes)" != "$BEFORE" ]]; then
    echo 'Comparison modified baseline images.' >&2
    exit 1
fi
PASSED=1
if [[ "$RECORD" == 1 ]]; then echo 'Review recorded images, then run make vrt to compare.'; fi
