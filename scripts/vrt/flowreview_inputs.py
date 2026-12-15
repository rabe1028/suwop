import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

APP = (
    "App/",
    "Sources/",
    "Resources/",
    "Config/",
    "crates/",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "Package.swift",
    "Makefile",
    "project.yml",
    "VRT/Host/",
    "VRT/Tests/",
    "NativeAcceptance/",
    "Tests/fixtures/",
    "scripts/apple/",
    "mise.toml",
    "mise.lock",
    ".cargo/",
    ".gitattributes",
)
RUNNER = (
    "VRT/UITests/",
    "VRT/Flows/",
    "VRT/flow-shards.json",
    "VRT/environment.json",
    "VRT/simslim.json",
    "tools/flowreview/.gitignore",
    "tools/flowreview/Cargo.lock",
    "tools/flowreview/Cargo.toml",
    "tools/flowreview/runner/",
    "tools/flowreview/src/",
    "tools/flowreview/tests/",
    "tools/flowreview/viewer/",
    "scripts/vrt/flowreview-base.sh",
    "scripts/vrt/flowreview-capture.sh",
    "scripts/vrt/flowreview_ci.py",
    "scripts/vrt/basic_flows.py",
    "scripts/vrt/flowreview_inputs.py",
    "scripts/vrt/vrt.py",
    "mise.toml",
    "mise.lock",
    "rust-toolchain.toml",
    ".cargo/",
    ".gitattributes",
    ".python-version",
    "scripts/__init__.py",
    "scripts/vrt/__init__.py",
    ".github/actions/setup-ci/",
    ".github/workflows/ci.yml",
)
SIDES = {"app": APP, "runner": RUNNER}


def git(checkout, *args, env=None):
    return subprocess.run(  # noqa: S603
        ["git", "-C", str(checkout), *args],  # noqa: S607
        check=True,
        capture_output=True,
        text=True,
        env=env,
    ).stdout


def index_of(checkout):
    return git(checkout, "rev-parse", "--path-format=absolute", "--git-path", "index").strip()


def known(checkout, path):
    return (checkout / path).exists() or bool(git(checkout, "ls-files", "--", path))


def working_tree(checkout, paths):
    with tempfile.TemporaryDirectory() as scratch:
        index = Path(scratch) / "index"
        shutil.copyfile(index_of(checkout), index)
        env = {**os.environ, "GIT_INDEX_FILE": str(index)}
        present = [path for path in paths if known(checkout, path)]
        if present:
            git(checkout, "add", "--all", "--", *present, env=env)
            # Copying the index can make a recent same-size edit look clean.
            # Rehash present inputs even if Git's cached stat data still matches.
            existing = [path for path in present if (checkout / path).exists()]
            if existing:
                git(checkout, "add", "--renormalize", "--", *existing, env=env)
        return git(checkout, "write-tree", env=env).strip()


def content_id(checkout, paths):
    checkout = Path(checkout)
    listing = git(checkout, "ls-tree", working_tree(checkout, paths), "--", *paths)
    return hashlib.sha256(listing.encode()).hexdigest()


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in SIDES:
        raise SystemExit("Usage: flowreview_inputs.py app|runner <checkout>")
    print(content_id(sys.argv[2], SIDES[sys.argv[1]]))
