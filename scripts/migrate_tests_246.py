"""Port bridge constructors and audit Rust tests against the PR 6 tip."""

import argparse
import collections
import io
import pathlib
import re
import subprocess
import tarfile


def migrate_models(source, root):
    pattern = re.compile(r"(?m)(?<!-> )\bModel \{\n(?P<indent> +)(?=\S)")
    for match in reversed(list(pattern.finditer(source))):
        start = match.start()
        indent = match["indent"]
        end = source.find("\n" + indent[4:] + "}", match.end())
        if end < 0:
            continue
        body = source[match.end() - len(indent) : end]
        if not re.search(r"(?m)^" + indent + r"state[:,]", body):
            continue
        if not re.search(r"(?m)^" + indent + r"\.\.", body):
            continue
        fields = re.split(r"(?m)(?=^" + indent + r"(?:\w+[:,]|\.\.))", body)
        fixture = "Default::default()"
        other = ""
        for field in fields:
            if field.strip() == "state,":
                fixture = "state"
            elif field.strip().startswith("state:"):
                fixture = field.strip()[6:].strip().rstrip(",")
            else:
                other += field
        other = re.sub(r"\.\.(new|model)\s*$", r"..\1.model", other)
        other = other.replace("..Model::", ".." + root + "::app::Model::")
        if source[:start].endswith(root + "::app::"):
            start -= len(root + "::app::")
        elif source[:start].endswith("::"):
            continue
        source = (
            source[:start]
            + root
            + "::app::TestLibrary { state: "
            + fixture
            + ", model: "
            + root
            + "::app::Model {\n"
            + other
            + "\n"
            + indent[4:]
            + "}"
            + source[end:]
        )
    return source


def migrate_rust(source, root):
    source = migrate_models(source, root).replace("SavedLibrary", "CatalogFixture")
    source = re.sub(
        r"(?m)^ +ShellOperation::(?:Persist\(_\)|ReadState) => (?:Ok\()?Value::Null\)?,\n",
        "",
        source,
    )
    return source.replace(
        "ShellOperation::Persist(_) | ShellOperation::ReleaseImportStaging",
        "ShellOperation::ReleaseImportStaging",
    )


def migrate_swift(source):
    source = re.sub(
        r"\b(CoreBridge|RustRuntime)\(\)",
        r"\1(root: testCatalogRoot())",
        source,
    )
    source = re.sub(
        r'(?m)^( +)let read = try [^\n]*update\(\["type": .string\("initialize"\), '
        r'"scope": .string\("library"\)\][^\n]*\n'
        r" +let (\w+) = try #require\(resolve\(read, value: .null\).first\)\n"
        r" +_ = try resolve\(\2, value: .null\)\n",
        r"\1try bridge.initializeCatalog()\n",
        source,
    )
    return source.replace(
        'case "readState", "persist", "saveCredential": return .null',
        'case "saveCredential": return .null',
    )


def migrate():
    groups = [
        (pathlib.Path("Tests/SuwopShellTests").glob("*.swift"), migrate_swift),
        (pathlib.Path("crates/suwop-core/tests").rglob("*.rs"), migrate_rust),
        (pathlib.Path("crates/suwop-core/src").rglob("*test*.rs"), migrate_rust),
        (pathlib.Path("crates/suwop-core/src").rglob("tests/*.rs"), migrate_rust),
    ]
    for paths, rewrite in groups:
        for path in sorted(paths):
            source = path.read_text()
            if rewrite is migrate_rust:
                root = "crate" if "src" in path.parts else "suwop_core"
                updated = rewrite(source, root)
            else:
                updated = rewrite(source)
            if source != updated:
                path.write_text(updated)


def tests(source):
    return collections.Counter(
        re.findall(r"#\[test\]\s*(?:#\[[^\]]+\]\s*)*(?:async\s+)?fn\s+(\w+)", source)
    )


def compare(base):
    if not re.fullmatch("[a-fA-F0-9]{7,40}", base):
        raise ValueError("expected a commit SHA")
    data = subprocess.check_output(  # noqa: S603
        ["git", "archive", base, "crates"]  # noqa: S607
    )
    prior = {}
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        for entry in archive:
            if entry.isfile() and entry.name.endswith(".rs"):
                prior[pathlib.Path(entry.name)] = tests(archive.extractfile(entry).read().decode())
    for path in sorted(prior.keys() | set(pathlib.Path("crates").rglob("*.rs"))):
        old = prior.get(path, collections.Counter())
        new = tests(path.read_text()) if path.exists() else collections.Counter()
        if old or new:
            print(f"{path}\t{old.total()}\t{new.total()}\t{', '.join((old - new).elements())}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="fb2a1da")
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    if args.write:
        migrate()
    compare(args.base)
