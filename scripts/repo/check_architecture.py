"""Keep domain and Immich policy in Rust, with native I/O and presentation in Swift."""

import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CRATE_LAYERS = {
    "suwop-domain": set(),
    "suwop-catalog": {"suwop-domain"},
    "suwop-core": {"suwop-catalog", "suwop-domain"},
    "suwop-local-store": {"suwop-catalog", "suwop-core"},
    "suwop-ffi": {"suwop-catalog", "suwop-core", "suwop-local-store"},
}
DOMAIN_LIBRARIES = {"base64", "chrono", "chrono-tz", "schemars", "serde", "serde_json", "sha2"}
FORBIDDEN = {
    "domain orchestration": r"\b(?:Catalog|TransferCoordinator|ImmichClient|SHA1Value)\b",
    "hash algorithms": r"\b(?:CryptoKit|Insecure\.SHA1|SHA256\.hash)\b",
    "Immich routes": (
        r'["\'](?:/assets|assets/|/albums|albums/'
        r"|search/metadata|server/version|users/me|stacks/|asset-files(?:/|\?))"
    ),
    "library schema comparisons": r"\bschemaVersion\s*(?:==|!=)",
    "HTTP method literal comparisons": r'\.\s*method\s*==\s*"[^"\n]*"',
    "expected SHA-1 comparisons": (
        r"\bexpectedSha1\s*(?:==|!=)|(?:==|!=)\s*(?:\w+\??\.\s*)*expectedSha1\b"
    ),
}

WALL_CLOCK = (
    r"\b(?:timeIntervalSince1970|timeIntervalSinceNow|wallClockNow"
    r"|\w*[Uu]nixMilliseconds|unixDeadline)\b"
)
WALL_DATE = r"\bDate(?:\(\)|\.now\b)"
DEADLINE = r"\b\w*[Dd]eadline\w*\b"
ORDERING = r"(?<![<>=])(?:<=|>=|<|>)(?![<>=])"
OPERAND = r"[^\n;{}<>=]*"
WALL_CLOCK_DEADLINE_COMPARISON = re.compile(
    rf"(?:{WALL_CLOCK}{OPERAND}\s*{ORDERING}|{ORDERING}\s*{OPERAND}{WALL_CLOCK}"
    rf"|{WALL_DATE}{OPERAND}\s*{ORDERING}\s*{OPERAND}{DEADLINE}"
    rf"|{DEADLINE}{OPERAND}\s*{ORDERING}\s*{OPERAND}{WALL_DATE})"
)

# Existing native submission/read guards and the provider acceptance fixture.
METHOD_EXCEPTIONS = {
    "App/AmazonEffects.swift": 'request.http.method == "GET"',
    "App/AppleShellThumbnails.swift": 'request.method == "GET"',
    "App/OrdinaryLivePairEffects.swift": 'request.method == "GET"',
    "App/OrdinaryLivePairRasterHTTP.swift": 'operation.method == "GET"',
    "App/PrivateVideoResponse.swift": 'operation.method == "GET"',
    "App/TransferSubmission.swift": 'request.method == "DELETE"',
}


def exposes_rusqlite(source: str) -> bool:
    source = re.sub(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"', "", source, flags=re.DOTALL)
    names = {"rusqlite"}
    for imports in re.findall(r"\buse\s+(?:::)?rusqlite\b([^;]*);", source):
        for item in imports.replace("}", "").split(","):
            if name := re.search(r"(\w+)\s*$", item):
                names.add(name[1])
    sqlite = re.compile(r"\b(?:" + "|".join(names) + r")\b")
    variants = r"(?:enum|trait)\b[^{]*\{(?:[^{}]|\{[^{}]*\})*\}"
    field = r"\w+\s*:\s*(?:[^,;{}<>]|<[^;{}]*>)*"
    declarations = re.findall(rf"\bpub\s+(?:{variants}|{field}|[^;{{}}]*)", source)
    return any(sqlite.search(declaration) for declaration in declarations)


def shipped_dependencies(manifest: dict) -> set[str]:
    tables = [manifest, *manifest.get("target", {}).values()]
    return {
        spec.get("package", name) if isinstance(spec, dict) else name
        for table in tables
        for kind in ("dependencies", "build-dependencies")
        for name, spec in table.get(kind, {}).items()
    }


def layer_violations(root: Path) -> list[str]:
    errors = []
    for path in sorted((root / "crates").glob("*/Cargo.toml")):
        manifest = tomllib.loads(path.read_text())
        crate = manifest["package"]["name"]
        relative = path.relative_to(root)
        if crate not in CRATE_LAYERS:
            errors.append(f"{relative}: declare the layer of {crate} in CRATE_LAYERS")
            continue
        dependencies = shipped_dependencies(manifest)
        internal = {name for name in dependencies if name.startswith("suwop-")}
        errors.extend(
            f"{relative}: {crate} must not depend on {name}"
            for name in sorted(internal - CRATE_LAYERS[crate])
        )
        if crate == "suwop-domain":
            errors.extend(
                f"{relative}: domain must stay free of I/O libraries, found {name}"
                for name in sorted(dependencies - internal - DOMAIN_LIBRARIES)
            )
    return errors


def violations(root: Path) -> list[str]:
    errors = layer_violations(root)
    manifest = root / "crates/suwop-core/Cargo.toml"
    if manifest.exists() and re.search(r"\brusqlite\b", manifest.read_text()):
        errors.append(f"{manifest.relative_to(root)}: core must not depend on rusqlite")
    for path in sorted((root / "crates/suwop-catalog/src").rglob("*.rs")):
        if exposes_rusqlite(path.read_text()):
            errors.append(f"{path.relative_to(root)}: catalog exposes rusqlite")
    for directory in ("App", "Sources/SuwopShell"):
        for path in sorted((root / directory).rglob("*.swift")):
            if "Generated" in path.parts:
                continue
            relative = path.relative_to(root).as_posix()
            source = path.read_text()
            # Only file encryption. The archive adapter must still not import
            # the module wholesale or implement any original matching hashes.
            if relative == "Sources/SuwopShell/IndexArchive.swift":
                source = re.sub(
                    r"(?m)^ *import (?:enum CryptoKit\.AES|struct CryptoKit\.SymmetricKey)$",
                    "",
                    source,
                )
            exception = METHOD_EXCEPTIONS.get(relative)
            if exception:
                source = source.replace(exception, "", 1)
            for label, pattern in FORBIDDEN.items():
                if re.search(pattern, source):
                    errors.append(f"{relative}: {label} must live in suwop-core")
            if WALL_CLOCK_DEADLINE_COMPARISON.search(source):
                errors.append(f"{relative}: native deadline checks must use a monotonic clock")
    # Offline Rust integration tests share one binary; an undeclared module never runs.
    for suite in sorted((root / "crates").glob("*/tests/suite")):
        declared = set(re.findall(r"^mod (\w+);", (suite / "main.rs").read_text(), re.MULTILINE))
        for path in sorted(suite.glob("*.rs")):
            if path.name != "main.rs" and path.stem not in declared:
                errors.append(f"{path.relative_to(root)}: declare it in {suite.name}/main.rs")
    return errors


if __name__ == "__main__":
    if errors := violations(ROOT):
        raise SystemExit("\n".join(errors))
