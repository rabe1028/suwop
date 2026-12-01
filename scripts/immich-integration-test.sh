#!/usr/bin/env bash
set -euo pipefail

MEASUREMENT=0
if [[ "$#" -eq 1 && "$1" == "--measure" ]]; then
  MEASUREMENT=1
  : "${SUWOP_IMMICH_MEASUREMENT_BINARY:?a measurement run requires its test binary}"
elif [[ "$#" -ne 0 ]]; then
  printf 'Unknown integration test argument\n' >&2
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export IMMICH_TEST_PROJECT="${IMMICH_TEST_PROJECT:-suwop-rust-test}"
COMPOSE=(docker compose -p "$IMMICH_TEST_PROJECT" -f "$ROOT/docker/immich-test/docker-compose.yml")
export IMMICH_VERSION="${IMMICH_VERSION:-v3.2.4}"
case "$IMMICH_VERSION" in
  v3.2.4) IMMICH_DIGEST=sha256:d317916b28090c33eb36b308464ea391f8b7df1d850fcfea227a39ec879718c2 ;;
  v3.3.3) IMMICH_DIGEST=sha256:bae7664ff3aa4c2c1fcbdcdd86b40b105643c5f861f3e6a770fc760089f25862 ;;
  *) printf 'Integration acceptance supports explicit v3.2.4 or v3.3.3 only\n' >&2; exit 1 ;;
esac
export IMMICH_DIGEST
export IMMICH_TEST_PORT="${IMMICH_TEST_PORT:-2289}"
export SUWOP_IMMICH_URL="${SUWOP_IMMICH_URL:-http://127.0.0.1:${IMMICH_TEST_PORT}}"

"${COMPOSE[@]}" --profile '*' config --format json | uv run --no-project python "$ROOT/scripts/check-immich-test-compose.py"

cleanup() {
  if [[ "${KEEP_IMMICH_TEST_ENV:-0}" != "1" ]]; then
    "${COMPOSE[@]}" down -v --remove-orphans
  fi
}
trap cleanup EXIT

"${COMPOSE[@]}" down -v --remove-orphans >/dev/null 2>&1 || true
bash "$ROOT/scripts/pull-test-images.sh" "${COMPOSE[@]}"
"${COMPOSE[@]}" up -d --pull never

if [[ "${IMMICH_TEST_PORT}" == "0" && "$MEASUREMENT" == "1" ]]; then
  endpoint="$("${COMPOSE[@]}" port immich-server 2283)"
  if [[ ! "$endpoint" =~ ^127\.0\.0\.1:([0-9]+)$ ]]; then
    printf 'Expected one dynamically published loopback port\n' >&2
    exit 1
  fi
  export SUWOP_IMMICH_URL="http://$endpoint"
fi

if ! SUWOP_IMMICH_API_KEY="$(uv run --no-project python "$ROOT/scripts/bootstrap_immich.py")"; then
  "${COMPOSE[@]}" ps >&2 || true
  "${COMPOSE[@]}" logs --no-color --tail=250 >&2 || true
  exit 1
fi
export SUWOP_IMMICH_API_KEY

export SUWOP_NATIVE_LIVE_EVIDENCE_DIR="${SUWOP_NATIVE_LIVE_EVIDENCE_DIR:-$(mktemp -d "${TMPDIR:-/tmp}/suwop-native-live-evidence.XXXXXX")}"
printf 'Synthetic native Live evidence: %s\n' "$SUWOP_NATIVE_LIVE_EVIDENCE_DIR"
# Verify the actual raw release, not merely the requested container tag. No credentials saved.
uv run --no-project python - <<'VERSION'
import json
import os
from pathlib import Path
from urllib.request import urlopen

with urlopen(os.environ["SUWOP_IMMICH_URL"] + "/api/server/version", timeout=15) as reply:
    actual = json.load(reply)
expected = [int(part) for part in os.environ["IMMICH_VERSION"][1:].split(".")]
if any(type(actual.get(field)) is not int for field in ("major", "minor", "patch")) or [actual.get(field) for field in ("major", "minor", "patch")] != expected or "prerelease" not in actual or actual["prerelease"] is not None:
    raise SystemExit("Actual server must match the selected stable acceptance release")
evidence = Path(os.environ["SUWOP_NATIVE_LIVE_EVIDENCE_DIR"])
evidence.mkdir(parents=True, exist_ok=True)
if any(evidence.iterdir()):
    raise SystemExit("Acceptance evidence directory must be new or empty")
(evidence / "server-version.json").write_text(json.dumps(actual) + "\n")
VERSION
"${COMPOSE[@]}" images --format json > "$SUWOP_NATIVE_LIVE_EVIDENCE_DIR/images.json"
suwop_test_container_id="$("${COMPOSE[@]}" ps -q immich-server)"
suwop_test_image_id="$(docker inspect --format '{{.Image}}' "$suwop_test_container_id")"
docker image inspect --format '{"id":{{json .Id}},"repoDigests":{{json .RepoDigests}}}' "$suwop_test_image_id" > "$SUWOP_NATIVE_LIVE_EVIDENCE_DIR/image-identity.json"
TEST_ARGS=(--ignored --test-threads=1)
if [[ "$IMMICH_VERSION" == v3.2.4 ]]; then
  # Positive mutations belong to the verified-write release. The native matrix case
  # instead asserts zero confirmation/Persist/PUT on this real old server.
  TEST_ARGS+=(--skip real_live_resource_plan_observes_shared_motion_without_mutation_authority)
  TEST_ARGS+=(--skip visibility::real_immich_single_image_visibility_removes_two_owned_albums_and_never_restores_them)
fi
run_cases() {
  if [[ "$MEASUREMENT" == "1" ]]; then
    (cd "$ROOT/crates/suwop-core"; "$SUWOP_IMMICH_MEASUREMENT_BINARY" "$@")
  else
    cargo test --locked -p suwop-core --test immich_live -- "$@"
  fi
}
run_cases "${TEST_ARGS[@]}" --list > "$SUWOP_NATIVE_LIVE_EVIDENCE_DIR/applicable-tests.txt"
uv run --no-project python - <<'LIST'
import os
from pathlib import Path

names = [line.removesuffix(": test") for line in Path(os.environ["SUWOP_NATIVE_LIVE_EVIDENCE_DIR"], "applicable-tests.txt").read_text().splitlines() if line.endswith(": test")]
expected = 16 if os.environ["IMMICH_VERSION"] == "v3.2.4" else 18
required = {"real_exact_release_native_image_write_gate_preserves_related_resources", "real_private_video_originals_are_pin_bound_read_only_and_cleanup_drift"}
required.add("real_selected_video_pin_writes_preserve_nonselected_native_graph_and_originals")
required.add("real_private_live_pair_originals_are_pin_bound_read_only_and_reject_drift")
required.add("real_paired_visibility_lock_restore_preserves_graph_and_originals")
if os.environ["IMMICH_VERSION"] == "v3.3.3":
    required.add("real_live_resource_plan_observes_shared_motion_without_mutation_authority")
if len(names) != expected or not all(any(name.endswith(case) for name in names) for case in required):
    raise SystemExit("Applicable integration case list does not match the explicit release matrix")
LIST
if [[ "$MEASUREMENT" == "1" ]]; then
  printf '%s\n' "$SUWOP_IMMICH_URL" > "$SUWOP_NATIVE_LIVE_EVIDENCE_DIR/measurement-url.txt"
  if [[ -n "${SUWOP_IMMICH_MEASUREMENT_EXCLUSIONS:-}" ]]; then
    while IFS= read -r excluded; do
      TEST_ARGS+=(--skip "$excluded")
    done < "$SUWOP_IMMICH_MEASUREMENT_EXCLUSIONS"
  fi
  run_cases "${TEST_ARGS[@]}" --list > "$SUWOP_NATIVE_LIVE_EVIDENCE_DIR/worker-tests.txt"
fi
run_cases "${TEST_ARGS[@]}"
