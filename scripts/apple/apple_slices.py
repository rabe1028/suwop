"""Bind CI release slices to one clean source revision before XCFramework assembly."""

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

TARGETS = (
    "aarch64-apple-darwin",
    "aarch64-apple-ios",
    "aarch64-apple-ios-sim",
)
CI_WORKFLOW = ".github/workflows/ci.yml"
ACTION_MANIFEST = re.compile(rb"\.github/actions/[A-Za-z0-9][A-Za-z0-9_.-]*/action\.ya?ml")
BUILD_INPUTS = (
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "mise.toml",
    "mise.lock",
    ".cargo",
    "crates",
    "Sources/CSuwop/include",
    "scripts/apple/build-rust-apple.sh",
    "scripts/apple/apple_slices.py",
    ".github/actions/setup-ci/action.yml",
    CI_WORKFLOW,
)
BUILD_RECEIPT = "build-inputs.json"
EXTERNAL_BUILD_INPUTS = (
    "ICU4X_DATA_DIR",
    "LIBSQLITE3_FLAGS",
    "LIBSQLITE3_SYS_USE_PKG_CONFIG",
    "SDKROOT",
    "SQLITE3_INCLUDE_DIR",
    "SQLITE3_LIB_DIR",
    "CROSS_COMPILE",
    "CPATH",
    "C_INCLUDE_PATH",
    "CPLUS_INCLUDE_PATH",
    "LIBRARY_PATH",
    "TOOLCHAINS",
)
EXTERNAL_COMPILER_OVERRIDES = re.compile(
    r"(?:(?:HOST|TARGET)_)?(?:CC|CXX|AR|RANLIB|CFLAGS|CXXFLAGS|CPPFLAGS|LDFLAGS|"
    r"ARFLAGS|RANLIBFLAGS|CXXSTDLIB)(?:_.*)?"
    r"|(?:CARGO_BUILD_)?(?:RUSTC(?:_.*)?|RUSTFLAGS)"
    r"|CARGO_(?:TARGET_.*_(?:LINKER|RUSTFLAGS)|ENCODED_RUSTFLAGS)"
)
COMPILER_ENV = {
    "DEVELOPER_DIR",
    "ImageOS",
    "ImageVersion",
    "IPHONEOS_DEPLOYMENT_TARGET",
    "MACOSX_DEPLOYMENT_TARGET",
}
BUILD_ENV_PREFIXES = (
    "CARGO_",
    "RUST",
    "CRATE_CC_",
    "HOST_",
    "TARGET_",
    "SQLITE",
    "LIBSQLITE3",
    "PKG_CONFIG",
    "RING_",
)


def revision():
    if subprocess.check_output(["/usr/bin/git", "status", "--porcelain"], text=True).strip():
        raise ValueError("CI slices require a clean source checkout")
    return subprocess.check_output(["/usr/bin/git", "rev-parse", "HEAD"], text=True).strip()


def identity(root, target, commit):
    if target not in TARGETS:
        raise ValueError("Unsupported Apple target")
    library = root / target / "libsuwop_ffi.a"
    if library.is_symlink() or not library.is_file() or library.stat().st_size == 0:
        raise ValueError(f"Missing release library: {target}")
    digest = hashlib.sha256()
    with library.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return {"target": target, "revision": commit, "sha256": digest.hexdigest()}


def stamp(root, target, commit):
    manifest = identity(root, target, commit)
    (root / target / "manifest.json").write_text(json.dumps(manifest) + "\n")


def verify(root, commit):
    digests = {}
    for target in TARGETS:
        expected = identity(root, target, commit)
        actual = json.loads((root / target / "manifest.json").read_text())
        if actual != expected:
            raise ValueError(f"Release slice does not match source revision or digest: {target}")
        digests[target] = expected["sha256"]
    return digests


def external_inputs(environment):
    return sorted(
        name
        for name in environment
        if name in EXTERNAL_BUILD_INPUTS or EXTERNAL_COMPILER_OVERRIDES.fullmatch(name)
    )


def require_standard_cargo_config():
    root = Path.cwd()
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    cargo_dirs = [directory / ".cargo" for directory in (root, *root.parents)] + [cargo_home]
    # Cargo configs can include other files or inject a different SDK or toolchain.
    if any(
        (directory / name).exists() or (directory / name).is_symlink()
        for directory in cargo_dirs
        for name in ("config", "config.toml")
    ):
        raise ValueError("Release slice reuse requires the standard Cargo configuration")


def apple_compiler_versions():
    # Cargo's native dependencies resolve their default tools through PATH.
    # The Apple system shims dispatch to the Xcode identified by the SDK key.
    for tool in ("cc", "clang", "clang++", "ar", "ranlib", "ld", "xcrun"):
        if shutil.which(tool) != f"/usr/bin/{tool}":
            raise ValueError(f"Release slice reuse requires the Apple system {tool}")
    return {
        tool: subprocess.check_output([f"/usr/bin/{tool}", "--version"], text=True)  # noqa: S603
        for tool in ("cc", "clang")
    }


def require_bundled_inputs():
    overrides = external_inputs(os.environ)
    if overrides:
        raise ValueError(
            "Release slice reuse requires bundled build inputs: " + ", ".join(overrides)
        )
    require_standard_cargo_config()


def apple_compiler_key():
    require_bundled_inputs()
    versions = json.dumps(apple_compiler_versions(), sort_keys=True).encode()
    return hashlib.sha256(versions).hexdigest()


def release_workflow_identity(commit, source):
    paths = [CI_WORKFLOW]
    for entry in source.split(b"\0"):
        _, _, path = entry.partition(b"\t")
        if ACTION_MANIFEST.fullmatch(path):
            paths.append(path.decode("ascii"))

    # The optional system parser belongs to the identified macOS runner image.
    # A missing or incompatible parser must leave the normal compile path available.
    try:
        documents = {
            path: subprocess.check_output(  # noqa: S603 - full SHA and fixed path patterns
                ["/usr/bin/git", "show", f"{commit}:{path}"]
            ).decode("utf-8")
            for path in paths
        }
        return subprocess.check_output(  # noqa: S603 - fixed system parser and tracked program
            ["/usr/bin/ruby", str(Path(__file__).with_name("apple-release-workflow.rb"))],
            input=json.dumps(documents).encode("utf-8"),
            env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"},
            timeout=5,
        )
    except (OSError, UnicodeDecodeError, subprocess.SubprocessError):
        return None


def build_key(commit, sdk, *, additional_inputs=(), targets=TARGETS, release=False):
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("Expected a full source revision")
    if not re.fullmatch(r"[0-9a-f]{64}", sdk):
        raise ValueError("Expected the Apple SDK fingerprint from this runner")
    require_bundled_inputs()
    command = ["/usr/bin/git", "ls-tree", "-r", "-z", commit]
    workflow = None
    if release:
        inputs = [path for path in BUILD_INPUTS if path != CI_WORKFLOW]
        # Include manifests and scripts for all local composites in the tracked action directory.
        command.extend(
            (
                "--",
                *inputs,
                ".github/actions",
                "scripts/apple/apple-release-workflow.rb",
                *additional_inputs,
            )
        )
    else:
        command.extend(("--", *BUILD_INPUTS, *additional_inputs))
    source = subprocess.check_output(command)  # noqa: S603 - validated SHA and fixed paths
    if release and any(
        entry.startswith((b"120000 ", b"160000 ")) and b"\t.github/actions" in entry
        for entry in source.split(b"\0")
    ):
        raise ValueError("Release slice reuse requires self-contained local actions")
    if release:
        workflow = release_workflow_identity(commit, source)
        if not workflow:
            raise ValueError("Release slice reuse requires a supported pinned workflow")
    versions = apple_compiler_versions()
    for tool in ("rustc", "cargo"):
        executable = shutil.which(tool)
        if not executable:
            raise ValueError(f"Missing pinned {tool}")
        versions[tool] = subprocess.check_output(  # noqa: S603 - resolved pinned tool
            [str(Path(executable).absolute()), "-Vv"], text=True
        )
    context = {
        "sdk": sdk,
        "targets": targets,
        "versions": versions,
        "environment": {
            name: value
            for name, value in os.environ.items()
            if name != "CARGO_BUILD_JOBS"
            and (
                name in COMPILER_ENV
                or name.startswith(BUILD_ENV_PREFIXES)
                or re.match(r"^(?:AARCH64_APPLE_[A-Z_]+)_(?:LIBSQLITE3|SQLITE)", name)
            )
        },
    }
    if workflow:
        context["release_workflow"] = hashlib.sha256(workflow).hexdigest()
    digest = hashlib.sha256(source + b"\0" + json.dumps(context, sort_keys=True).encode())
    return digest.hexdigest()


def record_build(root, commit, sdk):
    digests = verify(root, commit)
    path = root / BUILD_RECEIPT
    path.unlink(missing_ok=True)
    try:
        key = build_key(commit, sdk, release=True)
    except (OSError, ValueError, subprocess.SubprocessError):
        # Exact-revision packaging still uses the verified libraries and slice manifests.
        return False
    receipt = {
        "producer": commit,
        "inputs": key,
        "slices": digests,
    }
    path.write_text(json.dumps(receipt) + "\n")
    return True


def verify_equivalent(root, checkout, producer, sdk):
    # The caller selects the producer from a successful, trusted main job.
    if not re.fullmatch(r"[0-9a-f]{40}", producer):
        raise ValueError("Expected the original main build SHA")
    digests = verify(root, producer)
    receipt = json.loads((root / BUILD_RECEIPT).read_text())
    expected = {
        "producer": producer,
        "inputs": build_key(checkout, sdk, release=True),
        "slices": digests,
    }
    if receipt != expected:
        raise ValueError(
            "Release slice build inputs differ from this checkout or slice digests changed"
        )


def main():
    if sys.argv[1:] == ["compiler-key"]:
        print(apple_compiler_key())
        return
    root = Path("Generated/RustSlices")
    commit = revision()
    if len(sys.argv) == 3 and sys.argv[1] == "stamp":
        stamp(root, sys.argv[2], commit)
    elif sys.argv[1:] == ["verify"]:
        verify(root, commit)
    elif len(sys.argv) == 3 and sys.argv[1] == "record-build":
        if not record_build(root, commit, sys.argv[2]):
            print(
                "::warning::Release cache receipt unavailable for the freshly built slices.",
                file=sys.stderr,
            )
    elif len(sys.argv) == 3 and sys.argv[1] == "build-key":
        print(build_key(commit, sys.argv[2], release=True))
    elif len(sys.argv) == 4 and sys.argv[1] == "verify-equivalent":
        verify_equivalent(root, commit, sys.argv[2], sys.argv[3])
    else:
        raise ValueError(
            "Usage: apple_slices.py stamp TARGET | verify | compiler-key | build-key SDK |"
            " record-build SDK | verify-equivalent PRODUCER SDK"
        )


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
