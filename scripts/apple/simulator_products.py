"""Stage simulator test products once; bind and reuse them on other simulator runners."""

import hashlib
import json
import plistlib
import shutil
import sys
import tempfile
from pathlib import Path

from scripts.lib import verify
from scripts.vrt import vrt

SCHEMES = ("SuwopVRT", "SuwopPhotoKit")
BUILD_PRODUCTS = "DerivedData/SimulatorBuild/Build/Products"
PLATFORM = "Debug-iphonesimulator"
# Static archives, objects and module interfaces are already linked into the bundles.
BUILD_ONLY = ("*.a", "*.o", "*.swiftmodule", "include")
VRT_ENVIRONMENT = ("SUWOP_VRT_ARTIFACTS", "SUWOP_VRT_BASELINES", "SUWOP_VRT_RECORD")
RUST_FRAMEWORK = "RustCore.xcframework"
PHOTOKIT_INPUTS = "photokit-rust.json"
SIMULATOR_SLICE = "ios-arm64-simulator/libsuwop_ffi.a"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def identity():
    return {
        "schema_version": 2,
        "head": verify.capture(["git", "rev-parse", "HEAD"], vrt.ROOT),
        "source": verify.fingerprint(vrt.ROOT),
        "environment": vrt.CONFIG,
    }


def xctestrun(folder, scheme):
    runs = list(folder.glob(f"{scheme}_*.xctestrun"))
    require(len(runs) == 1, f"Expected one {scheme} xctestrun in {folder}")
    return runs[0]


def rust_digests(root):
    require(root.is_dir() and not root.is_symlink(), "Missing simulator Rust framework")
    files = {}
    for path in sorted(root.rglob("*")):
        require(
            not path.is_symlink() and (path.is_file() or path.is_dir()),
            "Invalid Rust framework entry",
        )
        if path.is_file():
            with path.open("rb") as stream:
                files[path.relative_to(root).as_posix()] = hashlib.file_digest(
                    stream, "sha256"
                ).hexdigest()
    require({"Info.plist", SIMULATOR_SLICE} <= files.keys(), "Missing simulator Rust slice")
    return files


def stage(output, source_identity, *, defer_photokit=False):
    """Copy only what test-without-building needs and bind it to this checkout."""
    require(not output.exists() or not any(output.iterdir()), "Product output must be empty")
    products = vrt.ROOT / BUILD_PRODUCTS
    schemes = ("SuwopVRT",) if defer_photokit else SCHEMES
    runs = [xctestrun(products, scheme) for scheme in schemes]
    skipped_bundles = ("SuwopPhotoKitHost.app", "SuwopPhotoKitTests-Runner.app")
    ignored = (*BUILD_ONLY, *skipped_bundles) if defer_photokit else BUILD_ONLY
    shutil.copytree(
        products / PLATFORM,
        output / PLATFORM,
        symlinks=True,
        ignore=shutil.ignore_patterns(*ignored),
    )
    for run in runs:
        shutil.copy2(run, output)
    if defer_photokit:
        framework = vrt.ROOT / "Generated" / RUST_FRAMEWORK
        expected = rust_digests(framework)
        shutil.copytree(framework, output / RUST_FRAMEWORK)
        require(
            rust_digests(output / RUST_FRAMEWORK) == expected,
            "Simulator Rust framework changed while staging",
        )
        (output / PHOTOKIT_INPUTS).write_text(json.dumps(expected, indent=2) + "\n")
    require(identity() == source_identity, "Source changed while the products were built")
    (output / "manifest.json").write_text(json.dumps(source_identity, indent=2) + "\n")


def require_identity(products):
    manifest = json.loads((products / "manifest.json").read_text())
    require(manifest == identity(), "Products were built from another source or environment")


def override_locale(target, language, region):
    target.update(TestLanguage=language, TestRegion=region)
    overrides = {"-AppleLanguages": f"({language})", "-AppleLocale": f"{language}_{region}"}
    for key in ("CommandLineArguments", "UITargetAppCommandLineArguments"):
        arguments = target.get(key, [])
        for index, flag in enumerate(arguments[:-1], start=1):
            if flag in overrides:
                arguments[index] = overrides[flag]


def vrt_run(products, artifacts, *, locale=None):
    require_identity(products)
    path = xctestrun(products, "SuwopVRT")
    run = plistlib.loads(path.read_bytes())
    targets = [value for key, value in run.items() if not key.startswith("__")]
    require(targets, "xctestrun has no test targets")
    values = {
        "SUWOP_VRT_ARTIFACTS": str(artifacts),
        "SUWOP_VRT_BASELINES": str(vrt.BASELINES),
        "SUWOP_VRT_RECORD": "0",
    }
    for target in targets:
        environment = target.get("EnvironmentVariables", {})
        require(set(VRT_ENVIRONMENT) <= set(environment), "xctestrun lacks the VRT environment")
        environment.update(values)
        if locale is not None:
            override_locale(target, *locale)
    return path, plistlib.dumps(run)


def prepare_vrt(products, artifacts, output_name=None):
    """Point the prebuilt VRT run at this lane's baselines and artifacts; never record."""
    path, data = vrt_run(products, artifacts)
    if output_name:
        path = path.with_name(output_name)
    path.write_bytes(data)
    return path


def prepare_flow(products, artifacts, language, region):
    path, data = vrt_run(products, artifacts, locale=(language, region))
    # Not in the capture artifacts directory: __TESTROOT__ is relative to the xctestrun file.
    with tempfile.NamedTemporaryFile(
        prefix="flow-review-", suffix=".xctestrun", dir=path.parent, delete=False
    ) as run:
        run.write(data)
        return Path(run.name)


def prepare_photokit(products):
    require_identity(products)
    app = products / PLATFORM / "SuwopPhotoKitHost.app"
    require(app.is_dir(), "Missing PhotoKit host app")
    return xctestrun(products, "SuwopPhotoKit"), app


def prepare_photokit_rust(products):
    require_identity(products)
    expected = json.loads((products / PHOTOKIT_INPUTS).read_text())
    source = products / RUST_FRAMEWORK
    require(rust_digests(source) == expected, "PhotoKit Rust framework digest mismatch")
    destination = vrt.ROOT / "Generated" / RUST_FRAMEWORK
    require(not destination.parent.is_symlink(), "PhotoKit build output must be in the checkout")
    if destination.exists() or destination.is_symlink():
        require(
            rust_digests(destination) == expected,
            "Existing PhotoKit Rust framework does not match the producer",
        )
        return
    destination.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
        copied = Path(temporary) / RUST_FRAMEWORK
        shutil.copytree(source, copied)
        require(
            rust_digests(copied) == expected,
            "PhotoKit Rust framework changed while preparing the build",
        )
        copied.rename(destination)


def main():
    operation, *args = sys.argv[1:]
    if operation == "identity":
        print(json.dumps(identity()))
    elif operation in ("stage", "stage-vrt"):
        stage(Path(args[0]), json.loads(args[1]), defer_photokit=operation == "stage-vrt")
    elif operation == "prepare-vrt":
        print(prepare_vrt(Path(args[0]), Path(args[1]), *args[2:]))
    elif operation == "prepare-flow":
        print(prepare_flow(Path(args[0]), Path(args[1]), *args[2:]))
    elif operation == "prepare-photokit":
        print("\n".join(str(path) for path in prepare_photokit(Path(args[0]))))
    elif operation == "prepare-photokit-rust":
        prepare_photokit_rust(Path(args[0]))
    else:
        raise ValueError(
            "Usage: simulator_products.py identity|stage|stage-vrt|prepare-vrt|prepare-flow|"
            "prepare-photokit|prepare-photokit-rust"
        )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError, plistlib.InvalidFileException) as error:
        sys.exit(str(error))
