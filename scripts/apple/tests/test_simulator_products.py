"""Prebuilt simulator products: runtime-only staging, source binding and lane environment."""

import contextlib
import io
import plistlib
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts.apple import simulator_products as products

IDENTITY = {"schema_version": 2, "head": "a" * 40, "source": "b" * 64, "environment": {}}
LOCALE_ARGUMENTS = {
    "Tests": ("CommandLineArguments",),
    "UITests": ("CommandLineArguments", "UITargetAppCommandLineArguments"),
}


def built(root, scheme, environment):
    folder = root / products.BUILD_PRODUCTS
    platform = folder / products.PLATFORM
    for path in (
        "Host.app/Host",
        "SuwopPhotoKitHost.app/SuwopPhotoKitHost",
        "Runner.app/Runner",
        "Lib.framework/Lib",
        "PackageFrameworks/P.framework/P",
        "libsuwop_ffi.a",
        "SuwopShell.o",
        "SuwopShell.swiftmodule/arm64.swiftmodule",
        "include/suwop.h",
    ):
        (platform / path).parent.mkdir(parents=True, exist_ok=True)
        (platform / path).write_text(path)
    (platform / "Host.app/Host").chmod(0o755)
    run = {
        "__xctestrun_metadata__": {"FormatVersion": 1},
        "Tests": {"EnvironmentVariables": dict(environment), "TestHostPath": "__TESTROOT__/x"},
        "UITests": {"EnvironmentVariables": dict(environment)},
    }
    (folder / f"{scheme}_iphonesimulator26.4-arm64.xctestrun").write_bytes(plistlib.dumps(run))


class ProductTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.output = self.root / "products"
        unbound = dict.fromkeys(products.VRT_ENVIRONMENT, "unbound")
        built(self.root, "SuwopVRT", {**unbound, "TZ": "UTC"})
        built(self.root, "SuwopPhotoKit", {})
        patches = (
            patch.object(products.vrt, "ROOT", self.root),
            patch.object(products.vrt, "BASELINES", self.root / "VRT/Baselines"),
            patch.object(products, "identity", lambda: dict(IDENTITY)),
        )
        for active in patches:
            active.start()
            self.addCleanup(active.stop)

    def tearDown(self):
        self.temp.cleanup()

    def test_stage_keeps_runtime_bundles_and_drops_build_only_outputs(self):
        products.stage(self.output, IDENTITY)
        staged = {p.relative_to(self.output).as_posix() for p in self.output.rglob("*")}
        self.assertIn("Debug-iphonesimulator/Host.app/Host", staged)
        self.assertIn("Debug-iphonesimulator/PackageFrameworks/P.framework/P", staged)
        self.assertIn("SuwopVRT_iphonesimulator26.4-arm64.xctestrun", staged)
        self.assertIn("SuwopPhotoKit_iphonesimulator26.4-arm64.xctestrun", staged)
        self.assertFalse(any(Path(p).suffix in {".a", ".o", ".swiftmodule"} for p in staged))
        self.assertFalse(any(p.startswith("Debug-iphonesimulator/include") for p in staged))
        host = self.output / "Debug-iphonesimulator/Host.app/Host"
        self.assertTrue(host.stat().st_mode & 0o100)
        with self.assertRaisesRegex(ValueError, "empty"):
            products.stage(self.output, IDENTITY)

    def test_vrt_lane_environment_replaces_build_values_and_never_records(self):
        products.stage(self.output, IDENTITY)
        artifacts = self.root / "artifacts"
        run = plistlib.loads(products.prepare_vrt(self.output, artifacts).read_bytes())
        for target in ("Tests", "UITests"):
            environment = run[target]["EnvironmentVariables"]
            self.assertEqual(environment["SUWOP_VRT_ARTIFACTS"], str(artifacts))
            self.assertEqual(environment["SUWOP_VRT_BASELINES"], str(self.root / "VRT/Baselines"))
            self.assertEqual(environment["SUWOP_VRT_RECORD"], "0")
        self.assertEqual(run["Tests"]["EnvironmentVariables"]["TZ"], "UTC")
        self.assertEqual(run["Tests"]["TestHostPath"], "__TESTROOT__/x")

    def test_secondary_test_run_retains_product_root_and_has_separate_capture_path(self):
        products.stage(self.output, IDENTITY)
        artifacts = self.root / "artifacts"
        primary = products.prepare_vrt(self.output, artifacts)
        worker_artifacts = artifacts / "host-worker-2"
        secondary = products.prepare_vrt(self.output, worker_artifacts, "host-worker-2.xctestrun")
        self.assertEqual(secondary.parent, primary.parent)
        self.assertEqual(products.xctestrun(self.output, "SuwopVRT"), primary)
        primary_run = plistlib.loads(primary.read_bytes())
        secondary_run = plistlib.loads(secondary.read_bytes())
        for target in ("Tests", "UITests"):
            env = secondary_run[target]["EnvironmentVariables"]
            self.assertEqual(env["SUWOP_VRT_ARTIFACTS"], str(worker_artifacts))
            env["SUWOP_VRT_ARTIFACTS"] = str(artifacts)
        self.assertEqual(secondary_run, primary_run)

    def test_prepared_flow_profiles_override_producer_locale_without_mutating_the_products(self):
        products.stage(self.output, IDENTITY)
        staged = products.xctestrun(self.output, "SuwopVRT")
        run = plistlib.loads(staged.read_bytes())
        for target, keys in LOCALE_ARGUMENTS.items():
            run[target].update(TestLanguage="ja", TestRegion="JP")
            for key in keys:
                run[target][key] = [
                    "-AppleLanguages",
                    "(ja)",
                    "-AppleTextDirection",
                    "NO",
                    "-AppleLocale",
                    "ja_JP",
                ]
        original = plistlib.dumps(run)
        staged.write_bytes(original)
        for language, region in (("en", "US"), ("ja", "JP")):
            with self.subTest(language=language, region=region):
                artifacts = self.root / f"capture-{language}"
                output = io.StringIO()
                with (
                    patch(
                        "sys.argv",
                        [
                            "simulator_products",
                            "prepare-flow",
                            str(self.output),
                            str(artifacts),
                            language,
                            region,
                        ],
                    ),
                    contextlib.redirect_stdout(output),
                ):
                    self.assertEqual(products.main(), 0)
                prepared = Path(output.getvalue().strip())
                self.assertEqual(prepared.parent, staged.parent)
                self.assertNotEqual(prepared, staged)
                profile_run = plistlib.loads(prepared.read_bytes())
                for target, keys in LOCALE_ARGUMENTS.items():
                    self.assertEqual(profile_run[target]["TestLanguage"], language)
                    self.assertEqual(profile_run[target]["TestRegion"], region)
                    for key in keys:
                        with self.subTest(target=target, key=key):
                            self.assertEqual(
                                profile_run[target][key],
                                [
                                    "-AppleLanguages",
                                    f"({language})",
                                    "-AppleTextDirection",
                                    "NO",
                                    "-AppleLocale",
                                    f"{language}_{region}",
                                ],
                            )
                    env = profile_run[target]["EnvironmentVariables"]
                    self.assertEqual(env["SUWOP_VRT_ARTIFACTS"], str(artifacts))
                    self.assertEqual(env["SUWOP_VRT_RECORD"], "0")
                self.assertEqual(profile_run["Tests"]["TestHostPath"], "__TESTROOT__/x")
                self.assertEqual(staged.read_bytes(), original)
                self.assertEqual(products.xctestrun(self.output, "SuwopVRT"), staged)

    def test_products_from_another_source_or_without_vrt_environment_are_rejected(self):
        products.stage(self.output, IDENTITY)
        with patch.object(products, "identity", lambda: {**IDENTITY, "head": "c" * 40}):
            with self.assertRaisesRegex(ValueError, "another source"):
                products.prepare_vrt(self.output, self.root / "artifacts")
            with self.assertRaisesRegex(ValueError, "another source"):
                products.prepare_flow(self.output, self.root / "artifacts", "en", "US")
            with self.assertRaisesRegex(ValueError, "another source"):
                products.prepare_photokit(self.output)
        path = products.xctestrun(self.output, "SuwopVRT")
        run = plistlib.loads(path.read_bytes())
        del run["UITests"]["EnvironmentVariables"]["SUWOP_VRT_ARTIFACTS"]
        path.write_bytes(plistlib.dumps(run))
        with self.assertRaisesRegex(ValueError, "lacks the VRT environment"):
            products.prepare_vrt(self.output, self.root / "artifacts")

    def tracked_source(self):
        products.verify.capture(["git", "init", "-q"], self.root)
        (self.root / ".gitignore").write_text(
            f"/{self.output.name}/\n/{products.BUILD_PRODUCTS}/\n"
        )
        source = self.root / "source.swift"
        source.write_text("original")
        products.verify.capture(["git", "add", "--", source.name], self.root)
        return source

    def current_identity(self):
        return {**IDENTITY, "source": products.verify.fingerprint(self.root)}

    def recorded_identity(self):
        recorded = io.StringIO()
        with (
            patch("sys.argv", ["simulator_products", "identity"]),
            contextlib.redirect_stdout(recorded),
        ):
            self.assertEqual(products.main(), 0)
        return recorded.getvalue()

    def test_staging_refuses_a_source_edited_during_the_build(self):
        source = self.tracked_source()
        with patch.object(products, "identity", self.current_identity):
            recorded = self.recorded_identity()
            source.write_text("changed during build")
            with (
                patch("sys.argv", ["simulator_products", "stage", str(self.output), recorded]),
                self.assertRaisesRegex(ValueError, "changed while the products were built"),
            ):
                products.main()
        self.assertFalse((self.output / "manifest.json").exists())

    def test_products_reject_a_source_edited_after_staging(self):
        source = self.tracked_source()
        with patch.object(products, "identity", self.current_identity):
            recorded = self.recorded_identity()
            with patch("sys.argv", ["simulator_products", "stage", str(self.output), recorded]):
                self.assertEqual(products.main(), 0)
            source.write_text("changed after staging")
            consumers = ((products.prepare_flow, ("en", "US")), (products.prepare_vrt, ()))
            for prepare, locale in consumers:
                with (
                    self.subTest(prepare=prepare.__name__),
                    self.assertRaisesRegex(ValueError, "another source"),
                ):
                    prepare(self.output, self.root / "artifacts", *locale)

    def test_photokit_products_name_the_installed_host_app(self):
        products.stage(self.output, IDENTITY)
        run, app = products.prepare_photokit(self.output)
        self.assertEqual(run.name, "SuwopPhotoKit_iphonesimulator26.4-arm64.xctestrun")
        self.assertEqual(app.name, "SuwopPhotoKitHost.app")

    def deferred(self):
        framework = self.root / "Generated" / products.RUST_FRAMEWORK
        library = framework / products.SIMULATOR_SLICE
        library.parent.mkdir(parents=True)
        library.write_bytes(b"archive")
        (framework / "Info.plist").write_bytes(plistlib.dumps({"CFBundlePackageType": "XFWK"}))
        products.stage(self.output, IDENTITY, defer_photokit=True)
        shutil.rmtree(framework)
        return framework

    def test_deferred_photokit_stages_verified_rust_without_the_native_test_bundle(self):
        framework = self.deferred()
        self.assertFalse(list(self.output.glob("SuwopPhotoKit_*.xctestrun")))
        self.assertFalse((self.output / products.PLATFORM / "SuwopPhotoKitHost.app").exists())
        self.assertFalse((self.output / products.PLATFORM / "libsuwop_ffi.a").exists())
        products.prepare_vrt(self.output, self.root / "captures")
        products.prepare_photokit_rust(self.output)
        products.prepare_photokit_rust(self.output)
        self.assertEqual((framework / products.SIMULATOR_SLICE).read_bytes(), b"archive")

    def test_deferred_photokit_rejects_another_revision_and_same_size_corruption(self):
        framework = self.deferred()
        with (
            patch.object(products, "identity", lambda: {**IDENTITY, "head": "c" * 40}),
            self.assertRaisesRegex(ValueError, "another source"),
        ):
            products.prepare_photokit_rust(self.output)
        (self.output / products.RUST_FRAMEWORK / products.SIMULATOR_SLICE).write_bytes(b"ARCHIVE")
        with self.assertRaisesRegex(ValueError, "digest mismatch"):
            products.prepare_photokit_rust(self.output)
        self.assertFalse(framework.exists())

    def test_deferred_photokit_keeps_a_different_existing_framework_intact(self):
        framework = self.deferred()
        products.prepare_photokit_rust(self.output)
        library = framework / products.SIMULATOR_SLICE
        library.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "Existing PhotoKit Rust framework"):
            products.prepare_photokit_rust(self.output)
        self.assertEqual(library.read_bytes(), b"changed")

    def test_duplicate_scheme_is_rejected_before_staging(self):
        folder = self.root / products.BUILD_PRODUCTS
        (folder / "SuwopVRT_iphonesimulator27.2-arm64.xctestrun").touch()
        with self.assertRaisesRegex(ValueError, "Expected one SuwopVRT"):
            products.stage(self.output, IDENTITY)
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
