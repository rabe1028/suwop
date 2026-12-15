#!/usr/bin/env bash
set -euo pipefail
if [[ ( $# != 5 && $# != 7 ) || -z "$4" || -z "$5" || ( $# == 7 && ( -z "$6" || -z "$7" ) ) ]]; then
    echo 'Usage: flowreview-capture.sh <checkout> <flows> <context, or empty for every context> <profile> <out> [<shard> <count>]' >&2
    exit 2
fi
head="$(cd "$(dirname "$0")/../.." && pwd)"
checkout="$(cd "$1" && pwd)"
flows="$(cd "$2" && pwd)"
source "$head/scripts/vrt/flowreview-base.sh"
products="${SUWOP_SIMULATOR_PRODUCTS:-}"
if [[ "$checkout" != "$head" ]]; then check_base; fi
context=$3
profile=$4
mkdir -p "$5"
out="$(cd "$5" && pwd)"
if [[ -n "$(ls -A "$out")" ]]; then
    echo "flowreview capture: $out is not empty." >&2
    exit 1
fi
cd "$head"
if [[ -n "$products" ]]; then products="$(cd "$products" && pwd)"; fi
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
if command -v mise > /dev/null; then PATH="$(mise bin-paths | tr '\n' ':')$PATH"; fi
# Not `mise trust`: it writes the user's trust store, and the capture already runs this checkout's scripts.
export MISE_TRUSTED_CONFIG_PATHS="$checkout${MISE_TRUSTED_CONFIG_PATHS:+:$MISE_TRUSTED_CONFIG_PATHS}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
vrt() { uv run --no-project python -m scripts.vrt.vrt "$@"; }
inputs() { uv run --no-project python -m scripts.vrt.flowreview_inputs "$@"; }
EXPECTED_XCODE="$(printf 'Xcode %s\nBuild version %s' "$(vrt config xcode)" "$(vrt config xcode_build)")"
if [[ "$(xcodebuild -version)" != "$EXPECTED_XCODE" ]]; then
    printf 'Select Xcode %s (%s) with DEVELOPER_DIR.\n' "$(vrt config xcode)" "$(vrt config xcode_build)" >&2
    exit 1
fi
artifacts="$checkout/DerivedData/FlowReviewArtifacts/$(date -u +%Y%m%dT%H%M%SZ)-$$"
prepared=""
head_lock=""
checkout_lock=""
udid=""
appearance=""
status_bar_set=0
cleanup() {
    local status=$?
    trap '' HUP INT TERM
    if [[ -n "$prepared" ]]; then rm -f "$prepared" || status=1; fi
    restore_base || status=1
    if [[ -n "$appearance" ]]; then xcrun simctl ui "$udid" appearance "$appearance" || status=1; fi
    if [[ "$status_bar_set" == 1 ]]; then xcrun simctl status_bar "$udid" clear || status=1; fi
    if [[ -n "$udid" ]]; then
        vrt bounded-simctl 20 shutdown "$udid" > "$artifacts/shutdown.log" 2>&1 || status=1
    fi
    if [[ -n "$checkout_lock" ]]; then rmdir "$checkout_lock" || status=1; fi
    if [[ -n "$head_lock" ]]; then rmdir "$head_lock" || status=1; fi
    if [[ -d "$artifacts" ]]; then echo "flowreview capture logs: $artifacts"; fi
    exit "$status"
}
take_lock() {
    local lock=$1 owner=$2 status=0
    changing=1
    if mutate mkdir "$lock"; then
        printf -v "$owner" '%s' "$lock"
    else
        echo "Another VRT run owns $lock." >&2
        status=1
    fi
    finish_change "$status"
}
trap cleanup EXIT
trap 'interrupted 129' HUP
trap 'interrupted 130' INT
trap 'interrupted 143' TERM
# Not a lock of its own: make vrt drives the same simulator.
mkdir -p DerivedData
take_lock DerivedData/VRT.lock head_lock
if [[ "$checkout" != "$head" ]]; then
    mkdir -p "$checkout/DerivedData"
    take_lock "$checkout/DerivedData/VRT.lock" checkout_lock
fi
mkdir -p "$artifacts"
stage() {
    local label=$1 started=$SECONDS status=0
    shift
    "$@" > "$artifacts/$label.log" 2>&1 || status=$?
    echo "flowreview capture: $label $((SECONDS - started))s"
    if [[ "$status" != 0 ]]; then
        tail -60 "$artifacts/$label.log" >&2
        return "$status"
    fi
}
plan="$artifacts/plan.json"
shard=${6:-}
count=${7:-}
paths=""
make_plan() {
    if [[ -n "${SUWOP_FLOWREVIEW_PLANS:-}${SUWOP_FLOWREVIEW_PLAN_KEY:-}" ]]; then
        paths="$(uv run --no-project python -m scripts.vrt.flowreview_ci use-plan \
            "${SUWOP_FLOWREVIEW_PLANS:?}" "${SUWOP_FLOWREVIEW_PLAN_KEY:?}" \
            "$flows" "$context" "$profile" "$shard" "$count" "$plan")"
        return
    fi
    cargo run --locked --quiet --manifest-path tools/flowreview/Cargo.toml -- \
        plan "$flows" ${context:+--context "$context"} --profile "$profile" > "$plan" || return
    if [[ -n "$shard" ]]; then
        paths="$(cargo run --locked --quiet --manifest-path tools/flowreview/Cargo.toml -- \
            shard "$plan" "$shard" "$count")"
    fi
}
stage plan make_plan
planned() { plutil -extract "$1" raw -o - "$plan"; }
if [[ "$(planned profile.platform)" != ios ]]; then
    echo "flowreview capture: profile $profile is not an iOS profile." >&2
    exit 1
fi
for key in xcode runtime device; do
    if [[ "$(planned "toolchain.$key")" != "$(vrt config "$key")" ]]; then
        echo "flowreview capture: the flows' toolchain $key differs from VRT/environment.json." >&2
        exit 1
    fi
done
revision() {
    local commit changes index tree
    commit="$(git -C "$1" rev-parse HEAD)" || return
    changes="$(git -C "$1" status --porcelain --untracked-files=no)" || return
    if [[ -z "$changes" ]]; then
        printf '%s\n' "$commit"
        return
    fi
    # Not untracked files: a capture's own output inside the checkout would make the next profile another revision.
    index="$(mktemp)" || return
    cp "$(git -C "$1" rev-parse --path-format=absolute --git-path index)" "$index" || return
    GIT_INDEX_FILE="$index" git -C "$1" add -u || return
    tree="$(GIT_INDEX_FILE="$index" git -C "$1" write-tree)" || return
    rm -f "$index"
    printf '%s-dirty-%s\n' "$commit" "$tree"
}
app_sha="$(revision "$checkout")"
runner_sha="$(inputs runner "$head")"
if [[ "$checkout" != "$head" ]]; then install_base; fi
udid="$(xcrun simctl list --json | vrt device)"
if [[ -z "$udid" ]]; then
    udid="$(xcrun simctl create "$(vrt name)" "$(vrt config device)" "$(vrt config runtime)")"
fi
stage slim simslim on "$udid" --profile VRT/simslim.json
stage verify-profile simslim verify "$udid" --profile VRT/simslim.json --json
appearance="$(xcrun simctl ui "$udid" appearance)"
xcrun simctl ui "$udid" appearance "$(planned profile.appearance)"
if clock="$(planned profile.status_bar_time 2> /dev/null)"; then
    status=0
    changing=1
    if mutate xcrun simctl status_bar "$udid" override --time "$clock"; then
        status_bar_set=1
    else
        status=$?
    fi
    finish_change "$status"
fi
in_checkout() { (cd "$checkout" && "$@"); }
prepare_products() {
    local status=0
    changing=1
    prepared="$(in_checkout mutate uv run --no-project python -m scripts.apple.simulator_products prepare-flow \
        "$products" "$artifacts" "$language" "$region")" || status=$?
    finish_change "$status"
}
language="$(planned profile.language)"
region="$(planned profile.region)"
if [[ -n "$products" ]]; then
    stage products prepare_products
    args=(-xctestrun "$prepared")
    action=test-without-building
else
    stage rust-simulator in_checkout bash scripts/apple/build-rust-apple.sh --simulator
    stage project in_checkout xcodegen generate
    args=(
        -clonedSourcePackagesDirPath "$checkout/DerivedData/SourcePackages"
        -project "$checkout/Suwop.xcodeproj" -scheme SuwopVRT
        -derivedDataPath "$checkout/DerivedData/FlowReview"
        -testLanguage "$language" -testRegion "$region" CODE_SIGNING_ALLOWED=NO
    )
    action="test"
fi
run_plan() {
    if [[ -n "$paths" ]]; then export TEST_RUNNER_FLOWREVIEW_PATHS="$paths"; fi
    TEST_RUNNER_FLOWREVIEW_PLAN="$plan" TEST_RUNNER_FLOWREVIEW_OUT="$out" \
        TEST_RUNNER_FLOWREVIEW_APP_SHA="$app_sha" TEST_RUNNER_FLOWREVIEW_RUNNER_SHA="$runner_sha" \
        xcodebuild "${args[@]}" -destination "platform=iOS Simulator,id=$udid" \
        -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1 \
        -only-testing:SuwopVRTUI/FlowReviewRunner/testPlan \
        -resultBundlePath "$artifacts/Tests.xcresult" "$action"
}
stage capture run_plan
if [[ ! -f "$out/trace.json" ]]; then
    echo "flowreview capture: the runner wrote no trace; see $artifacts/capture.log." >&2
    exit 1
fi
echo "flowreview capture: trace in $out"
