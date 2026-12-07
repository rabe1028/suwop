#!/usr/bin/env bash
set -euo pipefail

products="${1:?Test products directory is required}"
result="${2:?Results directory is required}"
result="$(cd "$result" && pwd)"
bundle="$products/SuwopHostLogicTests.xctest"
script_dir="$(cd "$(dirname "$0")" && pwd)"
sandbox=(sandbox-exec -f "$script_dir/host-logic-fixtures.sb")
if [[ -e "$result/tests.ids" ]] || ! mkdir "$result/.started"; then
    printf 'Use a fresh directory for native host test results: %s\n' "$result" >&2
    exit 1
fi
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
export DYLD_FRAMEWORK_PATH="$products:$products/PackageFrameworks"

# XCTest itself supplies the inventory, including tests declared in extensions.
developer="$(xcrun --sdk macosx --show-sdk-platform-path)/Developer"
xcrun --sdk macosx clang -fobjc-arc -Wall -Werror -F "$developer/Library/Frameworks" \
    -framework Foundation -framework XCTest \
    "-Wl,-rpath,$developer/Library/Frameworks" "-Wl,-rpath,$developer/usr/lib" \
    "$script_dir/host-logic-inventory.m" -o "$result/inventory" > "$result/inventory-build.log" 2>&1 || {
    printf 'Could not build the native test inventory. See %s/inventory-build.log\n' "$result" >&2
    exit 1
}
cancel_tests() {
    local status=$1 pid
    trap '' INT TERM
    while IFS= read -r pid; do kill -TERM "$pid" 2>/dev/null || true; done < <(jobs -pr)
    wait || true
    exit "$status"
}
trap 'cancel_tests 130' INT
trap 'cancel_tests 143' TERM
repo="$(cd "$script_dir/../.." && pwd)"
worker=(env PYTHONPATH="$repo" uv run --no-project python -B -m scripts.acceptance.host_logic_worker)
"${worker[@]}" 30 "${sandbox[@]}" "$result/inventory" "$bundle" \
    > "$result/inventory.raw" 2> "$result/inventory.log" &
wait "$!" || {
    printf 'Could not load the native test inventory. See %s/inventory.log\n' "$result" >&2
    exit 1
}
sed -nE "s@^-\\[([[:alnum:]_]+) (test[[:alnum:]_]+)\\]\$@\\1/\\2@p" "$result/inventory.raw" \
    | LC_ALL=C sort > "$result/inventory.ids"
total="$(awk 'END {print NR}' "$result/inventory.ids")"
if [[ "$total" -eq 0 || "$total" -ne "$(awk 'END {print NR}' "$result/inventory.raw")" ||
      -n "$(uniq -d "$result/inventory.ids")" ]]; then
    printf 'Native host test inventory is empty, unrecognized or contains duplicates.\n' >&2
    exit 1
fi

# The existing suites stay serial within one process. Only independent fixtures run alongside them.
required_suites=(
    OrdinaryLivePairPlaybackJoinTests
    PrivateVideoRenewalCancellationTests
    PrivateVideoRenewalOrderingTests
    PrivateVideoRenewalQuiescenceTests
)
for suite in "${required_suites[@]}"; do
    if ! grep -q "^$suite/" "$result/inventory.ids"; then
        printf 'The native host test suite %s is missing.\n' "$suite" >&2
        exit 1
    fi
done
groups=(logic live-join video-cancellation video-renewal held-hash held-preparation)
for group in "${groups[@]}"; do : > "$result/$group.expected"; done
while IFS= read -r id; do
    case "$id" in
        OrdinaryLivePairPlaybackJoinTests/*) group=live-join ;;
        PrivateVideoRenewalCancellationTests/*) group=video-cancellation ;;
        PrivateVideoRenewalOrderingTests/*|PrivateVideoRenewalQuiescenceTests/*) group=video-renewal ;;
        PrivateVideoRenewalTests/testHeldActualHashWorkerSurvivesOldDeadlineUsingSameFile) group=held-hash ;;
        PrivateVideoRenewalTests/testHeldHiddenPreparationSurvivesOldDeadlineWithoutEarlyAccess) group=held-preparation ;;
        *) group=logic ;;
    esac
    printf '%s\n' "$id" >> "$result/$group.expected"
done < "$result/inventory.ids"
for group in "${groups[@]}"; do
    if [[ ! -s "$result/$group.expected" ]]; then
        printf 'The native host test group %s is empty.\n' "$group" >&2
        exit 1
    fi
done

pids=()
for group in "${groups[@]}"; do
    selection="$(paste -sd, "$result/$group.expected")"
    mkdir -m 700 "$result/$group-fixtures"
    "${worker[@]}" 300 \
        "${sandbox[@]}" env SUWOP_HOST_FIXTURE_ROOT="$result/$group-fixtures" SUWOP_HOST_FIXTURES_SANDBOXED=1 \
        xcrun xctest -XCTest "$selection" "$bundle" > "$result/$group.log" 2>&1 &
    pids+=("$!")
done

failed=0
for index in "${!groups[@]}"; do
    group="${groups[$index]}"
    if ! wait "${pids[$index]}"; then
        printf 'Native host test group %s failed. See %s/%s.log\n' "$group" "$result" "$group" >&2
        failed=1
        continue
    fi
    sed -nE "s@^Test Case '-\\[SuwopHostLogicTests\\.([[:alnum:]_]+) (test[[:alnum:]_]+)\\]' passed .*@\\1/\\2@p" \
        "$result/$group.log" | LC_ALL=C sort > "$result/$group.ids"
    if ! cmp -s "$result/$group.expected" "$result/$group.ids"; then
        printf 'Native host test group %s did not pass its complete inventory. See %s/%s.log\n' \
            "$group" "$result" "$group" >&2
        failed=1
        continue
    fi
    expected="$(awk 'END {print NR}' "$result/$group.expected")"
    if ! awk -v expected="$expected" '
        /^Test Suite \047Selected tests\047 passed at / {
            if (getline && $2 == expected &&
                $0 ~ /^[[:space:]]+Executed [0-9]+ tests?, with 0 failures \(0 unexpected\) in /) completed++
        }
        END { exit completed != 1 }
    ' "$result/$group.log"; then
        printf 'Native host test group %s did not finish its XCTest suite. See %s/%s.log\n' \
            "$group" "$result" "$group" >&2
        failed=1
    fi
done
((failed == 0)) || exit 1
cp "$result/inventory.ids" "$result/tests.ids"
printf 'Native host logic: %s tests passed\n' "$total"
