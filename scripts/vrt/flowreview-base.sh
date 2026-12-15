#!/usr/bin/env bash
runner_source=tools/flowreview/runner/FlowReviewRunner.swift
runner_install=VRT/UITests/FlowReviewRunner.swift
base_runner=""
base_tests=""
changing=0
deferred_status=0
interrupted() {
    if [[ "$deferred_status" == 0 ]]; then deferred_status=$1; fi
    if [[ "$changing" == 0 ]]; then exit "$deferred_status"; fi
}
mutate() (
    trap '' HUP INT TERM
    exec "$@"
)
finish_change() {
    changing=0
    if [[ "$deferred_status" != 0 ]]; then exit "$deferred_status"; fi
    return "${1:-0}"
}
check_base() {
    local base_status
    if awk -v runner="$runner_source" '
        { sub(/#.*/, ""); count = split($0, words, /[^[:alnum:]_.\/-]+/)
          for (i = 1; i <= count; i++) if (words[i] == runner) found = 1 }
        END { exit !found }
    ' "$checkout/project.yml"; then
        runner_install="$runner_source"
    elif [[ -e "$checkout/$runner_install" || -L "$checkout/$runner_install" ]]; then
        echo "flowreview capture: $checkout/$runner_install already exists; an interrupted capture may have left it." >&2
        exit 1
    fi
    base_status="$(git --no-optional-locks -C "$checkout" status --porcelain --untracked-files=all)"
    base_status+="$(git --no-optional-locks -C "$checkout" status --porcelain --ignored --untracked-files=all -- VRT/UITests "$runner_install")"
    if [[ -n "$base_status" ]]; then
        echo "flowreview capture: base checkout $checkout has uncommitted changes or ignored files in its UI test or runner paths." >&2
        exit 1
    fi
}
copy_ui_tests() {
    shopt -s dotglob nullglob
    local file
    local -a sources=()
    for file in "$head/VRT/UITests/"*; do
        if [[ "${file##*/}" != FlowReviewRunner.swift ]]; then sources+=("$file"); fi
    done
    shopt -u dotglob nullglob
    mutate mkdir "$checkout/VRT/UITests" || return
    if [[ "${#sources[@]}" != 0 ]]; then
        mutate cp -R "${sources[@]}" "$checkout/VRT/UITests/"
    fi
}
install_base() {
    local status=0
    changing=1
    if mutate mv "$checkout/VRT/UITests" "$artifacts/base-UITests"; then
        base_tests="$artifacts/base-UITests"
    else
        status=$?
    fi
    finish_change "$status"
    changing=1
    copy_ui_tests || status=$?
    finish_change "$status"
    if [[ "$runner_install" == "$runner_source" ]]; then
        changing=1
        if mutate mv "$checkout/$runner_install" "$artifacts/base-FlowReviewRunner.swift"; then
            base_runner="$artifacts/base-FlowReviewRunner.swift"
        else
            status=$?
        fi
        finish_change "$status"
    fi
    changing=1
    mutate cp "$head/$runner_source" "$checkout/$runner_install" || status=$?
    finish_change "$status"
}
restore_base() {
    local status=0
    if [[ -n "$base_runner" ]]; then
        mutate mv -f "$base_runner" "$checkout/$runner_install" || status=1
    fi
    if [[ -n "$base_tests" ]]; then
        if [[ -e "$checkout/VRT/UITests" || -L "$checkout/VRT/UITests" ]] &&
            ! mutate find "$checkout/VRT/UITests" -depth -delete; then
            status=1
        else
            mutate mv "$base_tests" "$checkout/VRT/UITests" || status=1
        fi
    fi
    return "$status"
}

build_products() {
    local status=0
    changing=1
    # Not foreground make: wait handles cancellation promptly and job control isolates the entire build group.
    set -m
    MISE_TRUSTED_CONFIG_PATHS="$checkout${MISE_TRUSTED_CONFIG_PATHS:+:$MISE_TRUSTED_CONFIG_PATHS}" \
        make -C "$checkout" simulator-products &
    build_pid=$!
    set +m
    finish_change
    wait "$build_pid" || status=$?
    build_pid=""
    return "$status"
}

cleanup_build() {
    local status=$? _
    trap '' HUP INT TERM
    if [[ -n "$build_pid" ]]; then
        kill -s "$((deferred_status - 128))" -- "-$build_pid" 2>/dev/null || true
        # Not just wait on make: children can outlive it and still access the checkout.
        for _ in 1 2 3 4 5; do
            if ! kill -0 -- "-$build_pid" 2>/dev/null; then break; fi
            sleep 0.2
        done
        kill -KILL -- "-$build_pid" 2>/dev/null || true
        wait "$build_pid" 2>/dev/null || true
    fi
    restore_base && rmdir "$artifacts" || status=1
    exit "$status"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    set -euo pipefail
    head="$(cd "$(dirname "$0")/../.." && pwd)"
    checkout="$(cd "$1" && pwd)"
    check_base
    mkdir -p "$checkout/DerivedData"
    artifacts="$(mktemp -d "$checkout/DerivedData/FlowReviewBuild.XXXXXX")"
    build_pid=""
    trap cleanup_build EXIT
    trap 'interrupted 129' HUP
    trap 'interrupted 130' INT
    trap 'interrupted 143' TERM
    install_base
    build_products
fi
