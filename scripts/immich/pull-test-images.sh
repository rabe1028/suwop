#!/usr/bin/env bash
set -euo pipefail
# Retry transient registry errors before any fixtures or test mutations run.
# Accept the caller's compose argv so its project/file/version remain unchanged.
LOG="$(mktemp)"
trap 'rm -f "$LOG"' EXIT
# GHCR's per-minute limit outlasted 10s/20s waits (main run 39887115193).
WAITS=(15 30 60 60)
THROTTLED='toomanyrequests|too many requests|(^|[^0-9a-f])429([^0-9a-f]|$)'
REGISTRY_RETRY_AFTER='^[[:space:]]*(Error response from daemon: )?error from registry: retry-after: [0-9]+([.][0-9]+)?(ns|us|µs|μs|ms|s), allowed: [0-9]+/minute[[:space:]]*$'
GHCR_MANIFEST_EOF='^(Error response from daemon: |failed to copy: ).*(Head|Get) "https://ghcr\.io/v2/[^"[:space:]]+/manifests/sha256:[0-9a-f]{64}": (unexpected )?EOF[[:space:]]*$'
for attempt in 1 2 3 4 5; do
    status=0
    "$@" pull --policy missing > "$LOG" 2>&1 || status=$?
    cat "$LOG"
    if [[ "$status" == 0 ]]; then exit 0; fi
    if [[ "$attempt" == 5 ]] ||
       ! grep -Eiq -e "$THROTTLED" -e "$REGISTRY_RETRY_AFTER" -e "$GHCR_MANIFEST_EOF" "$LOG"; then
        exit "$status"
    fi
    wait="${WAITS[$((attempt - 1))]}"
    echo "Transient registry error during image acquisition; retry $attempt/4 after ${wait}s." >&2
    sleep "$wait"
done
