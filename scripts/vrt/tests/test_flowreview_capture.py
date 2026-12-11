import os
import subprocess
import tempfile
import unittest
from pathlib import Path

CAPTURE = Path(__file__).resolve().parents[1] / "flowreview-capture.sh"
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
            cp:*/base/VRT/UITests|cp:*/base/VRT/UITests/) point=base-install ;;
            cp:*/FlowReviewRunner.swift) point=runner ;;
            *) exit 0 ;;
        esac
        if [[ "$point" == "$INTERRUPT_AT" ]]; then
            printf '%s\\n' "$point" > "$FIRED"
            kill "-$CAPTURE_SIGNAL" "$PPID"
        fi ;;
    uv)
        case "$*" in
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
            echo '{}' > "$TEST_RUNNER_FLOWREVIEW_OUT/trace.json"
        fi ;;
    cargo) echo '{}' ;;
    plutil)
        case "$2" in
            profile.platform) echo ios ;;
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
    mise|simslim|xcodegen) exit 0 ;;
esac
"""


class FlowReviewCaptureTest(unittest.TestCase):
    def prepare(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        (self.root / "calls").touch()
        self.head = self.root / "head"
        self.base = self.root / "base"
        self.script = self.head / "scripts" / "vrt" / CAPTURE.name
        self.script.parent.mkdir(parents=True)
        self.script.write_bytes(CAPTURE.read_bytes())
        runner_source = self.head / "tools" / "flowreview" / "runner"
        runner_source.mkdir(parents=True)
        (runner_source / "FlowReviewRunner.swift").write_text("replacement")
        for checkout in (self.head, self.base):
            build = checkout / "scripts/apple/build-rust-apple.sh"
            build.parent.mkdir(parents=True)
            build.write_text("exit 0\n")
            (checkout / "VRT" / "UITests").mkdir(parents=True)
            (checkout / "VRT" / "UITests" / checkout.name).touch()
            (checkout / ".gitignore").write_text(
                "/DerivedData/\n/VRT/UITests/FlowReviewRunner.swift\n/VRT/UITests/*.local\n"
            )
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
            "plutil",
            "xcrun",
            "mise",
            "simslim",
            "xcodegen",
        ):
            (self.bin / tool).symlink_to(stub)

    def git(self, checkout, *args):
        subprocess.run(  # noqa: S603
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

    def capture(self, checkout, out, point="", signal="TERM", simulator=False, status_bar=False):
        return subprocess.run(  # noqa: S603
            ["/bin/bash", self.script, checkout, self.head, "", "fixture", self.root / out],
            env={
                **os.environ,
                "PATH": f"{self.bin}:/usr/bin:/bin",
                "INTERRUPT_AT": point,
                "CAPTURE_SIGNAL": signal,
                "FIRED": str(self.root / "fired"),
                "CALLS": str(self.root / "calls"),
                "SIMULATOR": str(int(simulator)),
                "STATUS_BAR": str(int(status_bar)),
            },
            capture_output=True,
            text=True,
            timeout=10,
        )

    def test_interrupt_restores_the_changes_made_before_exit(self):
        points = [
            ("head-lock", "head"),
            ("base-lock", "base"),
            ("backup", "base"),
            ("base-install", "base"),
            ("runner", "base"),
            ("runner", "head"),
        ]
        for point, side in points:
            for signal, status in (("INT", 130), ("TERM", 143)):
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

    def assert_no_staging(self):
        calls = (self.root / "calls").read_text()
        self.assertNotIn("VRT.lock", calls)
        self.assertNotIn("mv ", calls)
        self.assertNotIn("cp ", calls)
        for checkout in (self.head, self.base):
            self.assertFalse((checkout / "DerivedData/VRT.lock").exists())
            self.assertTrue((checkout / "VRT/UITests" / checkout.name).is_file())

    def test_refuses_an_existing_runner_without_touching_it(self):
        for side in ("head", "base"):
            with self.subTest(checkout=side):
                self.prepare()
                checkout = self.root / side
                runner = checkout / "VRT/UITests/FlowReviewRunner.swift"
                runner.write_text("previous install")
                result = self.capture(checkout, "out", "runner")
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(str(runner), result.stderr)
                self.assertIn("interrupted capture", result.stderr)
                self.assertEqual(runner.read_text(), "previous install")
                self.assertFalse((self.root / "fired").exists())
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
