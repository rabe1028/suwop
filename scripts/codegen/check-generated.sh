#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
cd "$ROOT"
cargo run --locked --quiet -p suwop-core --features swift-schema --bin schema > "$TEMP/schema.json"
uv run --no-project python -m scripts.codegen.generate_swift "$TEMP/Types.swift" < "$TEMP/schema.json"
diff -u Sources/SuwopShell/Generated/Types.swift "$TEMP/Types.swift"
