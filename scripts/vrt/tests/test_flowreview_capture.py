import json
import os
import plistlib
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

CAPTURE = Path(__file__).resolve().parents[1] / "flowreview-capture.sh"
BASE_SETUP = CAPTURE.with_name("flowreview-base.sh")
ROOT = CAPTURE.parents[2]
RUNNER = Path("tools/flowreview/runner/FlowReviewRunner.swift")
INSTALLED = Path("VRT/UITests/FlowReviewRunner.swift")
SIGNALS = (("INT", 130), ("TERM", 143), ("HUP", 129))
STUB = """#!/bin/bash
tool=${0##*/}
case "$tool" in
    mkdir|mv|cp)
        printf '%s\\n' "$tool $*" >> "$CALLS"
        "/bin/$tool" "$@" || exit $?
        case "$tool:${*: -1}" in
            mkdir:DerivedData/VRT.lock) point=head-lock ;;
            mkdir:*/base/DerivedData/VRT.lock) point=base-lock ;;
            mv:*/base-UITests) point=backup ;;
            mv:*/base-FlowReviewRunner.swift) point=runner-backup ;;
            mv:*/base/tools/flowreview/runner/FlowReviewRunner.swift) point=runner-restore ;;
            cp:*/base/VRT/UITests|cp:*/base/VRT/UITests/) point=base-install ;;
            cp:*/base/tools/flowreview/runner/FlowReviewRunner.swift) point=runner-modern ;;
            cp:*/FlowReviewRunner.swift) point=runner ;;
            *) exit 0 ;;
        esac
        if [[ "$point" == "$INTERRUPT_AT" ]]; then
            printf '%s\\n' "$point" > "$FIRED"
            kill "-$CAPTURE_SIGNAL" "$PPID" "$$"
        fi ;;
    uv)
        case "$*" in
            *'scripts.apple.simulator_products prepare-flow '*)
                printf 'prepare-flow %s|%s|%s|%s|%s\\n' "$PWD" "${@:7}" >> "$CALLS"
                exec "$REAL_UV" "$@" ;;
            *'scripts.apple.simulator_products identity') exec "$REAL_UV" "$@" ;;
            *'scripts.vrt.flowreview_ci '*) exec "$REAL_UV" "$@" ;;
            *'scripts.vrt.flowreview_inputs runner '*) echo fixture-runner-sha ;;
            *shutdown*) echo shutdown >> "$CALLS" ;;
            *'scripts.vrt.vrt device')
                cat > /dev/null
                if [[ "$SIMULATOR" == 1 ]]; then echo fixture-udid; else exit 99; fi ;;
            *) echo "${*: -1}" ;;
        esac ;;
    xcodebuild)
        if [[ "$1" == -version ]]; then
            printf 'Xcode xcode\\nBuild version xcode_build\\n'
        else
            printf 'xcodebuild %s\\n' "$*" >> "$CALLS"
            if [[ "$1" == -xctestrun && ! -f "$2" ]]; then exit 98; fi
            printf 'runner-env %s %s %s %s\\n' "$TEST_RUNNER_FLOWREVIEW_PLAN" \\
                "$TEST_RUNNER_FLOWREVIEW_OUT" "$TEST_RUNNER_FLOWREVIEW_APP_SHA" \\
                "$TEST_RUNNER_FLOWREVIEW_RUNNER_SHA" >> "$CALLS"
            printf 'runner-paths %s\\n' "$TEST_RUNNER_FLOWREVIEW_PATHS" >> "$CALLS"
            for path in tools/flowreview/runner/FlowReviewRunner.swift \\
                VRT/UITests/FlowReviewRunner.swift; do
                if [[ -f "$CAPTURE_CHECKOUT/$path" ]]; then
                    printf 'runner %s %s\\n' "$path" "$(cat "$CAPTURE_CHECKOUT/$path")" >> "$CALLS"
                fi
            done
            if [[ -f "$CAPTURE_CHECKOUT/VRT/UITests/head" &&
                ! -e "$CAPTURE_CHECKOUT/VRT/UITests/base" ]]; then
                echo 'head UI tests' >> "$CALLS"
            fi
            if [[ "$FAIL_CAPTURE" == 1 ]]; then exit 73; fi
            echo '{}' > "$TEST_RUNNER_FLOWREVIEW_OUT/trace.json"
        fi ;;
    cargo)
        if [[ "${*: -4:1}" == shard ]]; then
            printf 'select-shard %s %s %s\\n' "${@: -3}" >> "$CALLS"
            echo '["p02","p04"]'
        else
            echo '{}'
        fi ;;
    plutil)
        case "$2" in
            profile.platform) echo ios ;;
            profile.language) echo en ;;
            profile.region) echo US ;;
            profile.status_bar_time) if [[ "$STATUS_BAR" == 1 ]]; then echo 9:41; else exit 1; fi ;;
            *) echo "${2#toolchain.}" ;;
        esac ;;
    xcrun)
        [[ "$SIMULATOR" == 1 ]] || exit 99
        case "$2" in
            list) echo '{}' ;;
            ui) echo light ;;
            status_bar)
                echo "status_bar $3 $4" >> "$CALLS"
                if [[ "$4" == override && "$INTERRUPT_AT" == status-bar ]]; then
                    echo status-bar > "$FIRED"
                    kill "-$CAPTURE_SIGNAL" "$PPID"
                fi ;;
        esac ;;
    xcodegen) echo xcodegen >> "$CALLS" ;;
    make)
        if [[ -z "$BUILD_READY" ]]; then exec /usr/bin/make "$@"; fi
        builder=$PPID
        (
            while [[ ! -f "$BUILD_READY" ]]; do sleep 0.01; done
            kill "-$CAPTURE_SIGNAL" "$builder"
        ) &
        /bin/bash -c '
            record() { echo "$1" > "$FORWARDED"; exit "$2"; }
            trap "record HUP 129" HUP
            trap "record INT 130" INT
            trap "record TERM 143" TERM
            touch "$BUILD_READY"
            for attempt in {1..30}; do sleep 0.1; done
        ' ;;
    mise|simslim) exit 0 ;;
esac
"""


class FlowReviewCaptureTest(unittest.TestCase):
    def prepare(self, *, modern_base=False):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        (self.root / "calls").touch()
        self.head = self.root / "head"
        self.base = self.root / "base"
        self.script = self.head / "scripts" / "vrt" / CAPTURE.name
        self.script.parent.mkdir(parents=True)
        self.script.write_bytes(CAPTURE.read_bytes())
        shutil.copyfile(BASE_SETUP, self.script.with_name(BASE_SETUP.name))
        for checkout in (self.head, self.base):
            build = checkout / "scripts/apple/build-rust-apple.sh"
            build.parent.mkdir(parents=True)
            build.write_text('echo rust-simulator >> "$CALLS"\n')
            (checkout / "VRT" / "UITests").mkdir(parents=True)
            (checkout / "VRT" / "UITests" / checkout.name).touch()
            sources = "    sources: [VRT/UITests]\n"
            if checkout == self.head or modern_base:
                (checkout / RUNNER).parent.mkdir(parents=True)
                (checkout / RUNNER).write_text(
                    "replacement" if checkout == self.head else "original"
                )
                sources = f"    sources:\n      - path: VRT/UITests\n      - path: {RUNNER}\n"
            (checkout / "project.yml").write_text(f"targets:\n  SuwopVRTUI:\n{sources}")
            ignore = (
                (ROOT / ".gitignore").read_text()
                if checkout == self.head
                else "/DerivedData/\n/VRT/UITests/FlowReviewRunner.swift\n/VRT/UITests/*.local\n"
            )
            (checkout / ".gitignore").write_text(ignore)
            self.git(checkout, "init", "-q")
            self.git(checkout, "add", ".")
            self.git(checkout, "commit", "-qm", "fixture")
        self.bin = self.root / "bin"
        self.bin.mkdir()
        stub = self.bin / "stub"
        stub.write_text(STUB)
        stub.chmod(0o755)
        for tool in (
            "mkdir",
            "mv",
            "cp",
            "uv",
            "xcodebuild",
            "cargo",
            "make",
            "plutil",
            "xcrun",
            "mise",
            "simslim",
            "xcodegen",
        ):
            (self.bin / tool).symlink_to(stub)

    def build_products(self, checkout):
        products = self.head / "DerivedData/staged products"
        products.mkdir(parents=True)
        (products / "SuwopVRT_fixture.xctestrun").write_bytes(
            plistlib.dumps(
                {
                    "target": {
                        "EnvironmentVariables": {
                            "SUWOP_VRT_ARTIFACTS": "unbound",
                            "SUWOP_VRT_BASELINES": "unbound",
                            "SUWOP_VRT_RECORD": "0",
                        },
                    },
                }
            )
        )
        for repo in (self.head, self.base):
            for path in (
                "scripts/apple/simulator_products.py",
                "scripts/lib/verify.py",
                "scripts/vrt/vrt.py",
                "VRT/environment.json",
            ):
                destination = repo / path
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / path, destination)
            (repo / "Makefile").write_text(
                "simulator-products:\n"
                "\tuv run --no-project python -m scripts.apple.simulator_products identity"
                ' > "$$FIXTURE_PRODUCTS/manifest.json"\n'
            )
            self.git(repo, "add", ".")
            self.git(repo, "commit", "-qm", "product tools")
        command = ["/usr/bin/make", "-C", checkout, "simulator-products"]
        if checkout == self.base:
            command = ["/bin/bash", self.script.with_name(BASE_SETUP.name), self.base]
        return subprocess.run(  # noqa: S603
            command,
            cwd=self.head,
            env={**self.stub_env(), "FIXTURE_PRODUCTS": str(products)},
            check=True,
            capture_output=True,
            text=True,
            timeout=10,
        )

    def stub_env(self):
        return {
            **os.environ,
            "PATH": f"{self.bin}:/usr/bin:/bin",
            "CALLS": str(self.root / "calls"),
            "REAL_UV": shutil.which("uv"),
            "PYTHONDONTWRITEBYTECODE": "1",
        }

    def git(self, checkout, *args):
        return subprocess.run(  # noqa: S603
            [
                "/usr/bin/git",
                "-C",
                checkout,
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.com",
                "-c",
                "commit.gpgsign=false",
                *args,
            ],
            check=True,
            capture_output=True,
        )

    def run_base_build(self, **env):
        return subprocess.run(  # noqa: S603
            ["/bin/bash", self.script.with_name(BASE_SETUP.name), self.base],
            cwd=self.head,
            env={**self.stub_env(), **env},
            capture_output=True,
            text=True,
            timeout=10,
        )

    def capture(
        self,
        checkout,
        out,
        point="",
        signal="TERM",
        simulator=False,
        status_bar=False,
        *,
        shared=False,
        fail_capture=False,
        shard=(),
        plan_env=None,
    ):
        flows = self.head / "VRT/Flows" if plan_env else self.head
        return subprocess.run(  # noqa: S603
            ["/bin/bash", self.script, checkout, flows, "", "fixture", self.root / out, *shard],
            env={
                **self.stub_env(),
                "INTERRUPT_AT": point,
                "CAPTURE_SIGNAL": signal,
                "FIRED": str(self.root / "fired"),
                "SIMULATOR": str(int(simulator)),
                "STATUS_BAR": str(int(status_bar)),
                "SUWOP_SIMULATOR_PRODUCTS": "DerivedData/staged products" if shared else "",
                "CAPTURE_CHECKOUT": str(checkout),
                "FAIL_CAPTURE": str(int(fail_capture)),
                "SUWOP_FLOWREVIEW_PLANS": "",
                "SUWOP_FLOWREVIEW_PLAN_KEY": "",
                **(plan_env or {}),
            },
            capture_output=True,
            text=True,
            timeout=10,
        )

    def assert_base_build_restored(self):
        self.assertEqual((self.base / RUNNER).read_text(), "original")
        self.assertEqual(self.git(self.base, "status", "--porcelain").stdout, b"")
        self.assertEqual(list((self.base / "DerivedData").glob("FlowReviewBuild.*")), [])

    def test_failing_standalone_base_build_restores_checkout_and_returns_failure(self):
        self.prepare(modern_base=True)
        (self.base / "Makefile").write_text(
            "simulator-products:\n"
            "\ttest -f VRT/UITests/head\n"
            f"\tgrep -x replacement {RUNNER}\n"
            "\t@echo failing-build >&2\n"
            "\t@false\n"
        )
        self.git(self.base, "add", "Makefile")
        self.git(self.base, "commit", "-qm", "failing build")
        result = self.run_base_build()
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("failing-build", result.stderr)
        self.assert_base_build_restored()

    def test_standalone_base_build_shields_restoration_from_signals(self):
        for signal, _ in SIGNALS:
            with self.subTest(signal=signal):
                self.prepare(modern_base=True)
                (self.base / "Makefile").write_text("simulator-products:\n\t@true\n")
                self.git(self.base, "add", "Makefile")
                self.git(self.base, "commit", "-qm", "successful build")
                fired = self.root / "fired"
                result = self.run_base_build(
                    INTERRUPT_AT="runner-restore", CAPTURE_SIGNAL=signal, FIRED=str(fired)
                )
                self.assertEqual(fired.read_text().strip(), "runner-restore")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assert_base_build_restored()

    def test_cancelling_standalone_base_build_signals_the_build_group(self):
        for signal, status in SIGNALS:
            with self.subTest(signal=signal):
                self.prepare(modern_base=True)
                forwarded = self.root / "forwarded"
                result = self.run_base_build(
                    CAPTURE_SIGNAL=signal,
                    BUILD_READY=str(self.root / "ready"),
                    FORWARDED=str(forwarded),
                )
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertTrue(forwarded.is_file(), result.stderr)
                self.assertEqual(forwarded.read_text().strip(), signal)
                self.assert_base_build_restored()

    def test_interrupt_restores_the_changes_made_before_exit(self):
        points = [
            ("head-lock", "head"),
            ("base-lock", "base"),
            ("backup", "base"),
            ("base-install", "base"),
            ("runner", "base"),
        ]
        for point, side in points:
            for signal, status in SIGNALS:
                with self.subTest(point=point, checkout=side, signal=signal):
                    self.prepare()
                    checkout = self.root / side
                    runner = checkout / "VRT" / "UITests" / "FlowReviewRunner.swift"
                    result = self.capture(checkout, "out", point, signal)
                    self.assertEqual((self.root / "fired").read_text().strip(), point)
                    (self.root / "fired").unlink()
                    self.assertEqual(result.returncode, status, result.stderr)
                    self.assertFalse((self.head / "DerivedData" / "VRT.lock").exists())
                    self.assertFalse((self.base / "DerivedData" / "VRT.lock").exists())
                    self.assertEqual(
                        list((self.base / "VRT" / "UITests").iterdir()),
                        [self.base / "VRT" / "UITests" / "base"],
                    )
                    self.assertFalse(runner.exists())

    def test_prebuilt_head_captures_without_building(self):
        self.prepare()
        self.build_products(self.head)
        result = self.capture(self.head, "out", simulator=True, shared=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.root / "out/trace.json").is_file())
        calls = (self.root / "calls").read_text().splitlines()
        self.assertNotIn("rust-simulator", calls)
        self.assertNotIn("xcodegen", calls)
        products = self.head / "DerivedData/staged products"
        (artifacts,) = (self.head / "DerivedData/FlowReviewArtifacts").iterdir()
        (build,) = [line for line in calls if line.startswith("xcodebuild ")]
        self.assertIn(f"-xctestrun {products}/flow-review-", build)
        self.assertIn("-only-testing:SuwopVRTUI/FlowReviewRunner/testPlan", build)
        self.assertTrue(build.endswith(" test-without-building"), build)
        self.assertNotIn("-project ", build)
        self.assertNotIn("-testLanguage ", build)
        self.assertNotIn("-testRegion ", build)
        self.assertIn(f"prepare-flow {self.head}|{products}|{artifacts}|en|US", calls)
        sha = self.git(self.head, "rev-parse", "HEAD").stdout.decode().strip()
        self.assertIn(
            f"runner-env {artifacts}/plan.json {self.root}/out {sha} fixture-runner-sha", calls
        )
        self.assertEqual(list(products.glob("flow-review-*.xctestrun")), [])

    def test_prebuilt_base_captures_with_head_tests_without_building(self):
        self.prepare(modern_base=True)
        self.build_products(self.base)
        self.assertEqual(self.git(self.base, "status", "--porcelain").stdout, b"")
        result = self.capture(self.base, "out", simulator=True, shared=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.root / "out/trace.json").is_file())
        calls = (self.root / "calls").read_text().splitlines()
        self.assertNotIn("rust-simulator", calls)
        self.assertNotIn("xcodegen", calls)
        self.assertIn("head UI tests", calls)
        self.assertIn(f"runner {RUNNER} replacement", calls)
        (build,) = [line for line in calls if line.startswith("xcodebuild ")]
        self.assertTrue(build.endswith(" test-without-building"), build)
        (artifacts,) = (self.base / "DerivedData/FlowReviewArtifacts").iterdir()
        sha = self.git(self.base, "rev-parse", "HEAD").stdout.decode().strip()
        self.assertIn(
            f"runner-env {artifacts}/plan.json {self.root}/out {sha} fixture-runner-sha", calls
        )
        self.assertEqual(self.git(self.base, "status", "--porcelain").stdout, b"")

    def test_prebuilt_base_refuses_foreign_or_stale_products(self):
        for source in ("head", "stale base"):
            with self.subTest(source=source):
                self.prepare(modern_base=True)
                self.build_products(self.head if source == "head" else self.base)
                if source == "stale base":
                    (self.head / RUNNER).write_text("runner changed since build")
                result = self.capture(self.base, "out", simulator=True, shared=True)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(
                    "Products were built from another source or environment", result.stderr
                )
                calls = (self.root / "calls").read_text().splitlines()
                self.assertNotIn("rust-simulator", calls)
                self.assertNotIn("xcodegen", calls)
                self.assertFalse(any(line.startswith("xcodebuild ") for line in calls))
                self.assertFalse((self.root / "out/trace.json").exists())
                self.assertEqual(self.git(self.base, "status", "--porcelain").stdout, b"")

    def test_prebuilt_base_uses_the_head_plan_and_path_selection(self):
        self.prepare(modern_base=True)
        for name in ("basic_flows.py", "flowreview_ci.py", "flowreview_inputs.py"):
            shutil.copyfile(ROOT / "scripts/vrt" / name, self.head / "scripts/vrt" / name)
        (self.head / "VRT/Flows").mkdir()
        (self.head / "VRT/Flows/profiles.yaml").write_text("fixture")
        (self.head / "VRT/flow-shards.json").write_text('{"fixture":2}')
        self.build_products(self.base)
        plans = self.head / "DerivedData/FlowPlans"
        output = self.root / "matrix"
        subprocess.run(  # noqa: S603
            [
                self.bin / "uv",
                "run",
                "--no-project",
                "python",
                "-B",
                "-m",
                "scripts.vrt.flowreview_ci",
                "matrix",
                "--plans",
                plans,
            ],
            cwd=self.head,
            env={**self.stub_env(), "GITHUB_OUTPUT": str(output)},
            check=True,
            capture_output=True,
            text=True,
            timeout=10,
        )
        _, lane = json.loads(output.read_text().removeprefix("shards="))
        checkout = self.head / "DerivedData/FlowBase"
        self.base.rename(checkout)
        (self.root / "calls").write_text("")
        result = self.capture(
            checkout,
            "out",
            simulator=True,
            shared=True,
            shard=(str(lane["shard"]), str(lane["count"])),
            plan_env={
                "SUWOP_FLOWREVIEW_PLANS": str(plans),
                "SUWOP_FLOWREVIEW_PLAN_KEY": lane["plan_key"],
            },
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = (self.root / "calls").read_text().splitlines()
        self.assertFalse(any(line.startswith("select-shard ") for line in calls))
        self.assertIn('runner-paths ["p02","p04"]', calls)
        (artifacts,) = (checkout / "DerivedData/FlowReviewArtifacts").iterdir()
        self.assertEqual(
            (artifacts / "plan.json").read_bytes(), (plans / "fixture/plan.json").read_bytes()
        )

    def test_shard_selection_uses_the_full_plan_and_reaches_the_runner(self):
        self.prepare()
        result = self.capture(self.head, "out", simulator=True, shard=("2", "3"))
        self.assertEqual(result.returncode, 0, result.stderr)
        (artifacts,) = (self.head / "DerivedData/FlowReviewArtifacts").iterdir()
        calls = (self.root / "calls").read_text().splitlines()
        self.assertIn(f"select-shard {artifacts / 'plan.json'} 2 3", calls)
        self.assertIn('runner-paths ["p02","p04"]', calls)
        self.assertEqual((artifacts / "plan.json").read_text(), "{}\n")

    def test_source_head_builds_without_installing_a_runner(self):
        self.prepare()
        result = self.capture(self.head, "out", simulator=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = (self.root / "calls").read_text().splitlines()
        self.assertIn("rust-simulator", calls)
        self.assertIn("xcodegen", calls)
        (build,) = [line for line in calls if line.startswith("xcodebuild ")]
        self.assertTrue(build.endswith(" test"), build)
        self.assertIn("-testLanguage en -testRegion US", build)
        self.assertEqual(
            [line for line in calls if line.startswith("runner ")],
            [
                f"runner {RUNNER} replacement",
            ],
        )
        self.assertFalse((self.head / INSTALLED).exists())

    def test_modern_base_uses_head_runner_and_restores_its_own_on_success_and_failure(self):
        for failure in (False, True):
            with self.subTest(failure=failure):
                self.prepare(modern_base=True)
                result = self.capture(self.base, "out", simulator=True, fail_capture=failure)
                self.assertEqual(result.returncode, 73 if failure else 0, result.stderr)
                calls = (self.root / "calls").read_text().splitlines()
                self.assertIn("rust-simulator", calls)
                self.assertIn("xcodegen", calls)
                self.assertIn("head UI tests", calls)
                self.assertEqual(
                    [line for line in calls if line.startswith("runner ")],
                    [
                        f"runner {RUNNER} replacement",
                    ],
                )
                self.assertEqual((self.base / RUNNER).read_text(), "original")
                self.assertTrue((self.base / "VRT/UITests/base").is_file())
                self.assertFalse((self.base / "VRT/UITests/head").exists())
                self.assertEqual(self.git(self.base, "status", "--porcelain").stdout, b"")

    def test_interrupt_restores_modern_base_runner(self):
        for point in ("runner-backup", "runner-modern"):
            for signal, status in SIGNALS:
                with self.subTest(point=point, signal=signal):
                    self.prepare(modern_base=True)
                    result = self.capture(self.base, "out", point, signal)
                    self.assertEqual(result.returncode, status, result.stderr)
                    self.assertEqual((self.root / "fired").read_text().strip(), point)
                    self.assertEqual((self.base / RUNNER).read_text(), "original")
                    self.assertTrue((self.base / "VRT/UITests/base").is_file())
                    self.assertEqual(self.git(self.base, "status", "--porcelain").stdout, b"")

    def test_legacy_base_copies_runner_into_the_staged_ui_tests(self):
        self.prepare()
        result = self.capture(self.base, "out", simulator=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = (self.root / "calls").read_text().splitlines()
        self.assertIn("rust-simulator", calls)
        self.assertIn("xcodegen", calls)
        self.assertIn("head UI tests", calls)
        self.assertEqual(
            [line for line in calls if line.startswith("runner ")],
            [
                f"runner {INSTALLED} replacement",
            ],
        )
        self.assertFalse((self.base / INSTALLED).exists())
        self.assertTrue((self.base / "VRT/UITests/base").is_file())

    def assert_no_staging(self):
        calls = (self.root / "calls").read_text()
        self.assertNotIn("VRT.lock", calls)
        self.assertNotIn("mv ", calls)
        self.assertNotIn("cp ", calls)
        for checkout in (self.head, self.base):
            self.assertFalse((checkout / "DerivedData/VRT.lock").exists())
            self.assertTrue((checkout / "VRT/UITests" / checkout.name).is_file())

    def test_refuses_an_existing_runner_without_touching_it(self):
        self.prepare()
        runner = self.base / INSTALLED
        runner.write_text("previous install")
        result = self.capture(self.base, "out", "runner")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(str(runner), result.stderr)
        self.assertIn("interrupted capture", result.stderr)
        self.assertEqual(runner.read_text(), "previous install")
        self.assertFalse((self.root / "fired").exists())
        self.assert_no_staging()

    def test_leftover_head_runner_is_visible_in_git_status(self):
        self.prepare()
        (self.head / INSTALLED).touch()
        status = self.git(self.head, "status", "--porcelain").stdout.decode()
        self.assertEqual(status, f"?? {INSTALLED}\n")

    def test_refuses_ignored_runner_in_the_modern_base_source_path(self):
        self.prepare(modern_base=True)
        self.git(self.base, "rm", "--cached", str(RUNNER))
        with (self.base / ".gitignore").open("a") as ignore:
            ignore.write(f"/{RUNNER}\n")
        self.git(self.base, "add", ".gitignore")
        self.git(self.base, "commit", "-qm", "ignore original runner")
        result = self.capture(self.base, "out", simulator=True)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("ignored files", result.stderr)
        self.assertEqual((self.base / RUNNER).read_text(), "original")
        self.assert_no_staging()

    def test_refuses_a_dirty_base_without_staging(self):
        for file in ("base", "untracked", "ignored.local"):
            with self.subTest(file=file):
                self.prepare()
                changed = self.base / "VRT/UITests" / file
                changed.write_text("uncommitted")
                result = self.capture(self.base, "out", "backup")
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn("uncommitted changes", result.stderr)
                self.assertEqual(changed.read_text(), "uncommitted")
                self.assertFalse((self.root / "fired").exists())
                self.assert_no_staging()

    def test_ignored_base_artifacts_do_not_prevent_capture(self):
        self.prepare()
        artifacts = self.base / "DerivedData"
        artifacts.mkdir()
        cached = artifacts / "cached"
        cached.write_text("ignored")
        head_runner = self.head / "VRT/UITests/FlowReviewRunner.swift"
        head_runner.write_text("previous install")
        result = self.capture(self.base, "out", "runner")
        self.assertEqual(result.returncode, 143, result.stderr)
        self.assertEqual((self.root / "fired").read_text().strip(), "runner")
        self.assertEqual(cached.read_text(), "ignored")
        self.assertEqual(head_runner.read_text(), "previous install")

    def test_clears_only_its_status_bar_override_before_shutdown(self):
        for override, point in ((False, ""), (True, ""), (True, "status-bar")):
            with self.subTest(override=override, point=point):
                self.prepare()
                result = self.capture(
                    self.head,
                    "out",
                    point,
                    simulator=True,
                    status_bar=override,
                )
                self.assertEqual(result.returncode, 143 if point else 0, result.stderr)
                calls = (self.root / "calls").read_text().splitlines()
                self.assertEqual(
                    [line for line in calls if line.startswith(("status_bar", "shutdown"))],
                    (
                        ["status_bar fixture-udid override", "status_bar fixture-udid clear"]
                        if override
                        else []
                    )
                    + ["shutdown"],
                )

    def test_held_lock_is_not_removed(self):
        lock_path = Path("DerivedData/VRT.lock")
        for side in ("head", "base"):
            with self.subTest(checkout=side):
                self.prepare()
                checkout = self.root / side
                held = checkout / lock_path
                held.mkdir(parents=True)
                result = self.capture(checkout, f"out-{checkout.name}")
                self.assertEqual(result.returncode, 1)
                shown = lock_path if checkout == self.head else held
                self.assertIn(f"Another VRT run owns {shown}.", result.stderr)
                self.assertTrue(held.is_dir())
                held.rmdir()
                self.assertFalse((self.head / lock_path).exists())
