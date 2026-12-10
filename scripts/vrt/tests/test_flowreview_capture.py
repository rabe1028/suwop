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
        "/bin/$tool" "$@" || exit $?
        case "$tool:${*: -1}" in
            mkdir:DerivedData/VRT.lock) point=head-lock ;;
            mkdir:*/base/DerivedData/VRT.lock) point=base-lock ;;
            mv:*/base-UITests) point=backup ;;
            cp:*/base/VRT/UITests) point=base-install ;;
            cp:*/FlowReviewRunner.swift) point=runner ;;
            *) exit 0 ;;
        esac
        if [[ "$point" == "$INTERRUPT_AT" ]]; then
            printf '%s\\n' "$point" > "$FIRED"
            kill "-$CAPTURE_SIGNAL" "$PPID"
        fi ;;
    uv) echo "$*" | awk '{print $NF}' ;;
    xcodebuild) printf 'Xcode xcode\\nBuild version xcode_build\\n' ;;
    cargo) echo '{}' ;;
    plutil) case "$2" in profile.platform) echo ios ;; *) echo "${2#toolchain.}" ;; esac ;;
    git) echo fixture-sha ;;
    xcrun) exit 99 ;;
    mise) exit 0 ;;
esac
"""


class FlowReviewCaptureTest(unittest.TestCase):
    def prepare(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.head = self.root / "head"
        self.base = self.root / "base"
        self.script = self.head / "scripts" / "vrt" / CAPTURE.name
        self.script.parent.mkdir(parents=True)
        self.script.write_bytes(CAPTURE.read_bytes())
        runner_source = self.head / "tools" / "flowreview" / "runner"
        runner_source.mkdir(parents=True)
        (runner_source / "FlowReviewRunner.swift").write_text("replacement")
        for checkout in (self.head, self.base):
            (checkout / "VRT" / "UITests").mkdir(parents=True)
            (checkout / "VRT" / "UITests" / checkout.name).touch()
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
            "git",
            "xcrun",
            "mise",
        ):
            (self.bin / tool).symlink_to(stub)

    def capture(self, checkout, out, point="", signal="TERM"):
        return subprocess.run(  # noqa: S603
            ["/bin/bash", self.script, checkout, self.head, "", "fixture", self.root / out],
            env={
                **os.environ,
                "PATH": f"{self.bin}:/usr/bin:/bin",
                "INTERRUPT_AT": point,
                "CAPTURE_SIGNAL": signal,
                "FIRED": str(self.root / "fired"),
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
                    if point == "runner" and checkout == self.head:
                        runner.write_text("previous install")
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
