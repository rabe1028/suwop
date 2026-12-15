"""Enforce the source-level SQLite catalog invariants in design section 9."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RETIRED_FILES = {
    "LibraryPresentationIndex.swift",
    "CompactLibraryWire.swift",
    "TimelineSectionCache.swift",
}
OLD_EFFECT = re.compile(r"\b(?:Persist|ReadState|ReadStateVersioned|PersistIfCurrent)\b")
OLD_VERSION = re.compile(r"[@#]available\s*\(([^)]*)\)")
STORAGE = re.compile(
    r"\b(?:let|var)\s+\w+\s*[:=]\s*(?:\[\s*(?:StoredAsset|UnifiedPhoto)\s*\]|"
    r"Array\s*<\s*(?:StoredAsset|UnifiedPhoto)\s*>|PHFetchResult\b|PHAsset\.fetchAssets\b)"
)


def code(source: str) -> str:
    return re.sub(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"', "", source, flags=re.DOTALL)


def shell_operations(source: str):
    for start in re.finditer(r"\benum\s+ShellOperation\s*\{", source):
        depth = 1
        for match in re.finditer(r"[{}]", source[start.end() :]):
            depth += 1 if match[0] == "{" else -1
            if depth == 0:
                yield source[start.end() : start.end() + match.start()]
                break


def stored_fields(source: str):
    # Keep local scratch arrays and synchronous PhotoKit adapter calls legal.
    scopes = []
    types = r"\b(?:struct|class|actor|enum|extension)\s+\w+[^{}]*\{"
    for token in re.finditer(rf"{types}|[{{}}]|(?P<field>{STORAGE.pattern})", source):
        if token["field"]:
            if scopes and scopes[-1]:
                yield token["field"]
        elif token[0] == "}":
            if scopes:
                scopes.pop()
        else:
            scopes.append(token[0] != "{")


def violations(root: Path) -> list[str]:
    errors = []
    manifest = root / "crates/suwop-core/Cargo.toml"
    if manifest.exists() and re.search(r"\brusqlite\b", manifest.read_text()):
        errors.append("suwop-core depends directly on rusqlite")
    for path in sorted((root / "crates").rglob("*.rs")):
        source = code(path.read_text())
        if re.search(r"\bSavedLibrary\b", source):
            errors.append(f"{path.relative_to(root)} contains SavedLibrary")
        if any(OLD_EFFECT.search(body) for body in shell_operations(source)):
            errors.append(f"{path.relative_to(root)} contains a retired persistence effect")
    for directory in ("App", "Sources/SuwopShell"):
        for path in sorted((root / directory).rglob("*.swift")):
            name = path.relative_to(root).as_posix()
            source = code(path.read_text())
            if path.name in RETIRED_FILES or re.search(r"\bSavedLibrary\b", source):
                errors.append(f"{name} contains a retired catalog representation")
            for versions in OLD_VERSION.findall(source):
                if any(int(v) < 27 for v in re.findall(r"\b(?:iOS|macOS)\s+(\d+)", versions)):
                    errors.append(f"{name} targets an OS below 27")
            if "Generated" in path.parts:
                continue
            for field in stored_fields(source):
                if name == "App/AppleScan.swift" and field == "let assets: PHFetchResult":
                    continue
                errors.append(f"{name} retains library data in {field}")
    return errors


if __name__ == "__main__":
    if problems := violations(ROOT):
        raise SystemExit("\n".join(problems))
