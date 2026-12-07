#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
actual="$(cd "$ROOT" && uv run --no-project python -c 'import sys; print(sys.version.split()[0])')"
if [[ "$actual" != 3.12.13 ]]; then
  echo "Expected Python 3.12.13; got $actual." >&2
  exit 1
fi
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
export SUWOP_TOOL_PROBE="$TEMP/cargo-completed"
cat > "$TEMP/cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
echo 'cargo 1.100.1'
# Simulate first-use setup output larger than a pipe buffer. A head consumer
# kills this producer before its setup work can finish.
printf '%0128d\n' {1..2048}
touch "$SUWOP_TOOL_PROBE"
STUB
cat > "$TEMP/mise" <<'STUB'
#!/usr/bin/env bash
if [[ "$1" == ls ]]; then echo 'uv 0.11.24 mise.toml 0.11.24'; exit 0; fi
exit "${SUWOP_MISE_MISSING:-0}"
STUB
chmod +x "$TEMP"/{cargo,mise}
PATH="$TEMP:$PATH" bash "$ROOT/scripts/repo/check-tools.sh"
test -f "$SUWOP_TOOL_PROBE"
# Missing pinned tools must fail the check.
if SUWOP_MISE_MISSING=1 PATH="$TEMP:$PATH" bash "$ROOT/scripts/repo/check-tools.sh" 2>/dev/null; then
  echo "check-tools.sh accepted missing mise tools" >&2
  exit 1
fi

recipe="$(make -sn -C "$ROOT" generate-types)"
if [[ "$recipe" == *'/tmp/suwop-schema.json'* ]]; then
  echo 'generate-types uses the shared /tmp schema path' >&2
  exit 1
fi
# Match the printed recipe literally, without expanding its shell expressions.
# shellcheck disable=SC2016
if [[ "$recipe" != *'temp="$(mktemp -d)"'* ||
      "$recipe" != *'> "$temp/schema.json"'* ||
      "$recipe" != *'< "$temp/schema.json"'* ]]; then
  echo 'generate-types must write and read schema.json inside its mktemp directory' >&2
  exit 1
fi
