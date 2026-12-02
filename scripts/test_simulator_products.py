"""Prebuilt simulator products: runtime-only staging, source binding and lane environment."""

import plistlib
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import simulator_products as products

IDENTITY = {"schema_version": 2, "head": "a" * 40, "source": "b" * 64, "environment": {}}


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
        products.stage(self.output)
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
            products.stage(self.output)

    def test_vrt_lane_environment_replaces_build_values_and_never_records(self):
        products.stage(self.output)
        artifacts = self.root / "artifacts"
        run = plistlib.loads(products.prepare_vrt(self.output, artifacts).read_bytes())
        for target in ("Tests", "UITests"):
            environment = run[target]["EnvironmentVariables"]
            self.assertEqual(environment["SUWOP_VRT_ARTIFACTS"], str(artifacts))
            self.assertEqual(environment["SUWOP_VRT_BASELINES"], str(self.root / "VRT/Baselines"))
            self.assertEqual(environment["SUWOP_VRT_RECORD"], "0")
        self.assertEqual(run["Tests"]["EnvironmentVariables"]["TZ"], "UTC")
        self.assertEqual(run["Tests"]["TestHostPath"], "__TESTROOT__/x")

    def test_products_from_another_source_or_without_vrt_environment_are_rejected(self):
        products.stage(self.output)
        with patch.object(products, "identity", lambda: {**IDENTITY, "head": "c" * 40}):
            with self.assertRaisesRegex(ValueError, "another source"):
                products.prepare_vrt(self.output, self.root / "artifacts")
            with self.assertRaisesRegex(ValueError, "another source"):
                products.prepare_photokit(self.output)
        path = products.xctestrun(self.output, "SuwopVRT")
        run = plistlib.loads(path.read_bytes())
        del run["UITests"]["EnvironmentVariables"]["SUWOP_VRT_ARTIFACTS"]
        path.write_bytes(plistlib.dumps(run))
        with self.assertRaisesRegex(ValueError, "lacks the VRT environment"):
            products.prepare_vrt(self.output, self.root / "artifacts")

    def test_photokit_products_name_the_installed_host_app(self):
        products.stage(self.output)
        run, app = products.prepare_photokit(self.output)
        self.assertEqual(run.name, "SuwopPhotoKit_iphonesimulator26.4-arm64.xctestrun")
        self.assertEqual(app.name, "SuwopPhotoKitHost.app")

    def test_vrt_inventory_uses_both_prepared_bundles_and_rejects_filtered_recipes(self):
        products.stage(self.output)
        run_path = products.xctestrun(self.output, "SuwopVRT")
        run = {"__xctestrun_metadata__": {"FormatVersion": 1}}
        symbols = {}
        for name, host in products.VRT_TEST_HOSTS.items():
            path = f"{products.PLATFORM}/{host}.app"
            tests = f"PlugIns/{name}.xctest"
            run[name] = {
                "TestHostPath": f"__TESTROOT__/{path}",
                "TestBundlePath": f"__TESTHOST__/{tests}",
            }
            symbols[self.output / path / tests / name] = [f"{name}/ExampleTests/testExample"]

        def inspect(binary, name):
            self.assertEqual(binary.name, name)
            return symbols[binary]

        run_path.write_bytes(plistlib.dumps(run))
        with patch.object(products, "vrt_test_symbols", side_effect=inspect) as reader:
            self.assertEqual(
                products.vrt_inventory(self.output),
                {"schema_version": 1, "bundles": {p.name: cases for p, cases in symbols.items()}},
            )
            run["SuwopVRTUI"]["SkipTestIdentifiers"] = ["ExampleTests/testExample"]
            run_path.write_bytes(plistlib.dumps(run))
            with self.assertRaisesRegex(ValueError, "paths or filters"):
                products.vrt_inventory(self.output)
            self.assertEqual(reader.call_count, 3)

    def test_vrt_symbol_discovery_uses_objective_c_test_methods(self):
        demangled = b"\n".join(
            (
                b"@objc SuwopVRTUI.Sample.testSynchronous() -> ()",
                b"@objc SuwopVRTUI.Sample.testAsynchronous() async throws -> ()",
                b"@objc SuwopVRT.Sample.testWrongBundle() -> ()",
                b"@objc SuwopVRTUI.Sample.testHelper(_: Swift.Int) -> ()",
                b"SuwopVRTUI.Sample.testSwiftOnly() -> ()",
                b"implicit closure in @objc SuwopVRTUI.Sample.testIndirect() -> ()",
            )
        )
        results = [
            subprocess.CompletedProcess([], 0, stdout=output) for output in (b"symbols", demangled)
        ]
        with patch.object(products.subprocess, "run", side_effect=results):
            self.assertEqual(
                products.vrt_test_symbols(self.output / "SuwopVRTUI", "SuwopVRTUI"),
                ["SuwopVRTUI/Sample/testSynchronous", "SuwopVRTUI/Sample/testAsynchronous"],
            )

    def test_duplicate_scheme_is_rejected_before_staging(self):
        folder = self.root / products.BUILD_PRODUCTS
        (folder / "SuwopVRT_iphonesimulator27.2-arm64.xctestrun").touch()
        with self.assertRaisesRegex(ValueError, "Expected one SuwopVRT"):
            products.stage(self.output)
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
