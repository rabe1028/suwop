"""Reuse only the Debug Rust compiler input from a successful main simulator build."""

import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import BadZipFile, ZipFile

from scripts.apple import apple_slices
from scripts.apple import restore_apple_slices as artifacts
from scripts.apple.simulator_products import RUST_FRAMEWORK, SIMULATOR_SLICE, require, rust_digests

ARTIFACT = "simulator-debug-rust"
PUBLICATION_STEP = "Confirm simulator Rust publication"
STAGED = Path("Generated/SimulatorRustReuse")
FRAMEWORK = Path("Generated") / RUST_FRAMEWORK
RECEIPT = "receipt.json"
FILES = {
    "Info.plist",
    "ios-arm64-simulator/Headers/CSuwop/module.modulemap",
    "ios-arm64-simulator/Headers/CSuwop/suwop.h",
    SIMULATOR_SLICE,
}


def build_key(commit):
    # These are the values the simulator Rust build sets before invoking Cargo.
    os.environ.update(IPHONEOS_DEPLOYMENT_TARGET="27.0", MACOSX_DEPLOYMENT_TARGET="27.0")
    observations = [
        subprocess.check_output(["/usr/bin/xcodebuild", "-version"]),
        subprocess.check_output(
            ["/usr/bin/xcrun", "--sdk", "iphonesimulator", "--show-sdk-build-version"]
        ),
        subprocess.check_output(["/usr/bin/sw_vers", "-buildVersion"]),
    ]
    sdk = hashlib.sha256(b"\0".join(observations)).hexdigest()
    inputs = apple_slices.build_key(
        commit,
        sdk,
        additional_inputs=(
            "scripts/apple/restore_apple_slices.py",
            "scripts/apple/simulator_rust.py",
            "scripts/apple/simulator-products.sh",
        ),
        targets=("aarch64-apple-ios-sim/debug",),
    )
    return hashlib.sha256(f"{ARTIFACT}:{inputs}".encode()).hexdigest()


def stage(framework, destination, producer, key):
    with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
        folder = Path(temporary) / "compiler-inputs"
        copied = folder / RUST_FRAMEWORK
        files = rust_digests(framework)
        require(set(files) == FILES, "Unexpected simulator Rust framework files")
        shutil.copytree(framework, copied)
        require(rust_digests(copied) == files, "Simulator Rust framework changed while staging")
        receipt = {"producer": producer, "inputs": key, "files": files}
        (folder / RECEIPT).write_text(json.dumps(receipt) + "\n")
        folder.rename(destination)


def restore(raw, output, producer, artifact, key):
    require(len(raw) == artifact["size_in_bytes"], "Unexpected simulator Rust artifact size")
    require(len(raw) <= artifacts.MAX_ARCHIVE_BYTES, "Simulator Rust archive is too large")
    calculated_digest = f"sha256:{hashlib.sha256(raw).hexdigest()}"
    require(
        calculated_digest == artifact.get("digest"), "Unexpected simulator Rust artifact digest"
    )
    expected = {f"{RUST_FRAMEWORK}/{path}" for path in FILES} | {RECEIPT}
    require(
        not output.exists() and not output.is_symlink(), "Simulator Rust destination already exists"
    )
    output.parent.mkdir(exist_ok=True)
    with ZipFile(io.BytesIO(raw)) as archive:
        members = [entry for entry in archive.infolist() if not entry.is_dir()]
        require(
            len(members) == len(expected) and {entry.filename for entry in members} == expected,
            "Unexpected simulator Rust archive files",
        )
        require(
            sum(entry.file_size for entry in members) <= artifacts.MAX_UNPACKED_BYTES,
            "Simulator Rust archive is too large to unpack",
        )
        receipt = json.loads(archive.read(RECEIPT))
        require(
            receipt["producer"] == producer and receipt["inputs"] == key,
            "Simulator Rust compiler inputs differ",
        )
        with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
            folder = Path(temporary)
            for path in sorted(expected - {RECEIPT}):
                destination = folder / path
                destination.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(path) as source, destination.open("wb") as target:
                    shutil.copyfileobj(source, target)
            restored = folder / RUST_FRAMEWORK
            require(rust_digests(restored) == receipt["files"], "Simulator Rust framework changed")
            restored.rename(output)


def main():
    checkout = apple_slices.revision()
    key = build_key(checkout)
    if sys.argv[1:] == ["stage"]:
        stage(FRAMEWORK, STAGED, checkout, key)
        print(f"{ARTIFACT}-{checkout}-{int(os.environ['GITHUB_RUN_ATTEMPT'])}-{key}")
        return
    require(sys.argv[1:] == ["restore"], "Expected stage or restore")
    repository = os.environ["GITHUB_REPOSITORY"]
    require(re.fullmatch(r"[\w.-]+/[\w.-]+", repository), "Invalid GitHub repository")
    producer, artifact = artifacts.matching_artifact(
        repository,
        key,
        int(os.environ["GITHUB_RUN_ID"]),
        artifact_prefix=ARTIFACT,
        job_name="iOS test build",
        upload_step=PUBLICATION_STEP,
    )
    raw = artifacts.api(
        f"repos/{repository}/actions/artifacts/{artifact['id']}/zip", binary=True, timeout=25
    )
    restore(raw, FRAMEWORK, producer, artifact, key)
    print(producer)


if __name__ == "__main__":
    try:
        main()
    except (
        ValueError,
        OSError,
        KeyError,
        TypeError,
        BadZipFile,
        subprocess.SubprocessError,
    ) as error:
        sys.exit(str(error))
