"""Reject incomplete, stale, or modified CI libraries before packaging."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts.apple import apple_slices

RELEASE_WORKFLOW = rb"""
name: CI
on: [push, pull_request]
env:
  NEXTEST_PROFILE: ci
jobs:
  rust-lint:
    name: Rust lint
    runs-on: ubuntu-latest
  apple-verify:
    runs-on: macos-15
    steps:
      - uses: actions/checkout@d23441a48e516b6c34aea4fa41551a30e30af803
      - uses: ./.github/actions/ci-metrics
      - id: apple-sdk
        run: echo sdk
      - uses: ./.github/actions/setup-ci
      - name: Build release slices
        id: release-slices
        timeout-minutes: 105
        env:
          CARGO_BUILD_JOBS: '3'
          GH_TOKEN: ${{ github.token }}
          SUWOP_APPLE_SDK_IDENTITY: ${{ steps.apple-sdk.outputs.identity }}
        run: |
          set -euo pipefail
          if ! key="$(bash scripts/apple/build-rust-apple.sh --release-input-key)"; then
            key=
            unset SUWOP_APPLE_SDK_IDENTITY
          fi
          if [[ -n "$key" ]] &&
              producer="$(bash scripts/apple/build-rust-apple.sh --restore-release-slices "$key")"; then
            printf 'Using equivalent Rust slices built at %s\n' "$producer"
            printf 'producer=%s\npackage-args=--package-reuse %s\n' \
              "$producer" "$producer" >> "$GITHUB_OUTPUT"
          else
            bash scripts/apple/build-rust-apple.sh --slices
            printf 'package-args=--package\n' >> "$GITHUB_OUTPUT"
            # Later runs only restore verified slices from main pushes.
            if [[ "$GITHUB_EVENT_NAME" == push && "$GITHUB_REF" == refs/heads/main && -n "$key" &&
                -s Generated/RustSlices/build-inputs.json ]]; then
              printf 'artifact-name=apple-release-slices-%s-%s-%s\n' \
                "$GITHUB_SHA" "$GITHUB_RUN_ATTEMPT" "$key" >> "$GITHUB_OUTPUT"
            fi
          fi
      - name: Retain the revision-bound release slices
        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9
        with:
          path: Generated/RustSlices/
      - run: make private-live-mac-test
      - name: Preserve protected Live macOS playback evidence
        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9
        with:
          name: private-live-macos-${{ github.sha }}
      - name: Stop CI resource metrics
        uses: ./.github/actions/ci-metrics
        with:
          mode: stop
          name: apple
"""  # noqa: E501


class AppleSlicesTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for target in apple_slices.TARGETS:
            folder = self.root / target
            folder.mkdir()
            (folder / "libsuwop_ffi.a").write_bytes(target.encode())
            apple_slices.stamp(self.root, target, "current")

    def test_complete_current_set_is_accepted(self):
        apple_slices.verify(self.root, "current")

    def test_missing_target_is_rejected(self):
        (self.root / apple_slices.TARGETS[-1] / "libsuwop_ffi.a").unlink()
        with self.assertRaisesRegex(ValueError, "Missing release"):
            apple_slices.verify(self.root, "current")

    def test_modified_library_is_rejected(self):
        (self.root / apple_slices.TARGETS[0] / "libsuwop_ffi.a").write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "does not match"):
            apple_slices.verify(self.root, "current")

    def test_stale_revision_and_wrong_target_are_rejected(self):
        with self.assertRaisesRegex(ValueError, "does not match"):
            apple_slices.verify(self.root, "new-source")
        manifest = self.root / apple_slices.TARGETS[0] / "manifest.json"
        value = json.loads(manifest.read_text())
        value["target"] = apple_slices.TARGETS[1]
        manifest.write_text(json.dumps(value))
        with self.assertRaisesRegex(ValueError, "does not match"):
            apple_slices.verify(self.root, "current")

    def test_dirty_checkout_is_rejected(self):
        with (
            patch(
                "scripts.apple.apple_slices.subprocess.check_output", return_value=" M Cargo.lock"
            ),
            self.assertRaisesRegex(ValueError, "clean source"),
        ):
            apple_slices.revision()

    def test_clean_checkout_and_target_allowlist(self):
        with patch(
            "scripts.apple.apple_slices.subprocess.check_output", side_effect=["", "commit\n"]
        ):
            self.assertEqual(apple_slices.revision(), "commit")
        with self.assertRaisesRegex(ValueError, "Unsupported"):
            apple_slices.stamp(self.root, "../unknown", "current")

    def test_equivalent_reuse_preserves_the_original_slice_manifests(self):
        producer = "a" * 40
        checkout = "b" * 40
        sdk = "c" * 64
        for target in apple_slices.TARGETS:
            apple_slices.stamp(self.root, target, producer)
        before = {
            name: (self.root / name / "manifest.json").read_bytes() for name in apple_slices.TARGETS
        }
        with patch.object(apple_slices, "build_key", return_value="same-inputs") as key:
            self.assertTrue(apple_slices.record_build(self.root, producer, sdk))
            with self.assertRaisesRegex(ValueError, "source revision"):
                apple_slices.verify(self.root, checkout)
            apple_slices.verify_equivalent(self.root, checkout, producer, sdk)
            key.assert_called_with(checkout, sdk, release=True)
            self.assertEqual(
                before,
                {name: (self.root / name / "manifest.json").read_bytes() for name in before},
            )
            with self.assertRaisesRegex(ValueError, "source revision"):
                apple_slices.verify_equivalent(self.root, checkout, "d" * 40, sdk)
            key.return_value = "new-inputs"
            with self.assertRaisesRegex(ValueError, "build inputs differ"):
                apple_slices.verify_equivalent(self.root, checkout, producer, sdk)
            key.return_value = "same-inputs"
            slice_target = apple_slices.TARGETS[0]
            (self.root / slice_target / "libsuwop_ffi.a").write_bytes(b"compiled differently")
            apple_slices.stamp(self.root, slice_target, producer)
            apple_slices.verify(self.root, producer)
            with self.assertRaisesRegex(ValueError, "slice digests changed"):
                apple_slices.verify_equivalent(self.root, checkout, producer, sdk)

    def test_missing_reuse_key_keeps_fresh_slices_usable_without_publication(self):
        producer = "a" * 40
        sdk = "c" * 64
        for target in apple_slices.TARGETS:
            apple_slices.stamp(self.root, target, producer)
        receipt = self.root / apple_slices.BUILD_RECEIPT
        receipt.write_text("stale receipt")
        with patch.object(
            apple_slices, "build_key", side_effect=ValueError("workflow parser unavailable")
        ):
            self.assertFalse(apple_slices.record_build(self.root, producer, sdk))
        self.assertFalse(receipt.exists())
        self.assertEqual(set(apple_slices.verify(self.root, producer)), set(apple_slices.TARGETS))

    def test_external_compiler_data_forces_local_build(self):
        for name in (
            "ICU4X_DATA_DIR",
            "LIBSQLITE3_FLAGS",
            "LIBSQLITE3_SYS_USE_PKG_CONFIG",
            "SDKROOT",
            "TOOLCHAINS",
            "CFLAGS",
            "CFLAGS_aarch64_apple_ios",
            "TARGET_CPPFLAGS",
            "RUSTFLAGS",
            "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER",
        ):
            with (
                self.subTest(name=name),
                patch.dict(os.environ, {name: f"-include {self.root}/input.h"}, clear=True),
                self.assertRaisesRegex(ValueError, "requires bundled build inputs"),
            ):
                apple_slices.build_key("a" * 40, "b" * 64)

    def test_cargo_configuration_overrides_force_local_build(self):
        config = self.root / "config.toml"
        for override in (
            '[env]\nICU4X_DATA_DIR = { value = "/tmp/icu", force = true }\n',
            '[env]\nCFLAGS = "-include /tmp/sqlite.h"\n',
            '[build]\nrustflags = ["-Clink-arg=@/tmp/link-flags"]\n',
            '[target.aarch64-apple-darwin]\nlinker = "/tmp/compiler"\n',
            'include = ["other.toml"]\n',
            '[env]\nSDKROOT = "/tmp/Apple.sdk"\n',
        ):
            config.write_text(override)
            with (
                self.subTest(override=override),
                patch.dict(os.environ, {"CARGO_HOME": str(self.root)}, clear=True),
                patch.object(apple_slices.Path, "cwd", return_value=self.root),
                self.assertRaisesRegex(ValueError, "requires the standard Cargo configuration"),
            ):
                apple_slices.build_key("a" * 40, "b" * 64)

    def test_parent_cargo_configuration_forces_local_build(self):
        cargo = self.root / ".cargo"
        checkout = self.root / "checkout"
        cargo.mkdir()
        checkout.mkdir()
        (cargo / "config.toml").write_text("[build]\njobs = 4\n")
        with (
            patch.dict(os.environ, {"CARGO_HOME": str(checkout)}, clear=True),
            patch.object(apple_slices.Path, "cwd", return_value=checkout),
            self.assertRaisesRegex(ValueError, "requires the standard Cargo configuration"),
        ):
            apple_slices.build_key("a" * 40, "b" * 64)

    def test_build_key_changes_for_sdk_and_build_flags(self):
        checkout = "a" * 40
        with (
            patch.dict(os.environ, {"CARGO_HOME": str(self.root)}, clear=True),
            patch.object(apple_slices, "require_standard_cargo_config"),
            patch.object(apple_slices, "apple_compiler_versions", return_value={}),
            patch.object(apple_slices.shutil, "which", return_value="/fixture/rust-tool"),
            patch.object(
                apple_slices.subprocess,
                "check_output",
                side_effect=[
                    b"tree",
                    "rustc",
                    "cargo",
                ]
                * 6,
            ),
        ):
            baseline = apple_slices.build_key(checkout, "a" * 64)
            os.environ["CARGO_BUILD_JOBS"] = "2"
            self.assertEqual(baseline, apple_slices.build_key(checkout, "a" * 64))
            self.assertNotEqual(baseline, apple_slices.build_key(checkout, "b" * 64))
            os.environ["CARGO_PROFILE_RELEASE_OPT_LEVEL"] = "1"
            self.assertNotEqual(baseline, apple_slices.build_key(checkout, "a" * 64))
            del os.environ["CARGO_PROFILE_RELEASE_OPT_LEVEL"]
            os.environ["SQLITE_MAX_VARIABLE_NUMBER"] = "25000"
            self.assertNotEqual(baseline, apple_slices.build_key(checkout, "a" * 64))
            del os.environ["SQLITE_MAX_VARIABLE_NUMBER"]
            os.environ["CRATE_CC_NO_DEFAULTS"] = "1"
            self.assertNotEqual(baseline, apple_slices.build_key(checkout, "a" * 64))
            self.assertTrue({"mise.toml", "mise.lock"} <= set(apple_slices.BUILD_INPUTS))

    def test_different_apple_compiler_version_cannot_reuse_slices(self):
        with (
            patch.dict(os.environ, {}, clear=True),
            patch.object(apple_slices, "require_standard_cargo_config"),
            patch.object(apple_slices.shutil, "which", side_effect=lambda tool: f"/usr/bin/{tool}"),
            patch.object(
                apple_slices.subprocess,
                "check_output",
                side_effect=[
                    b"tree",
                    "Apple clang 17",
                    "Apple clang 17",
                    "rustc",
                    "cargo",
                    b"tree",
                    "Apple clang 18",
                    "Apple clang 18",
                    "rustc",
                    "cargo",
                ],
            ),
        ):
            self.assertNotEqual(
                apple_slices.build_key("a" * 40, "b" * 64),
                apple_slices.build_key("a" * 40, "b" * 64),
            )

    @unittest.skipUnless(Path("/usr/bin/ruby").is_file(), "System Ruby is unavailable")
    def test_release_workflow_projection(self):
        try:
            subprocess.run(
                ["/usr/bin/ruby", "-rpsych", "-e", ""],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=5,
            )
        except (OSError, subprocess.SubprocessError):
            self.skipTest("System Ruby cannot load Psych")
        workflow = RELEASE_WORKFLOW
        run = apple_slices.subprocess.check_output
        revision = "a" * 40
        setup = ".github/actions/setup-ci/action.yml"
        metrics = ".github/actions/ci-metrics/action.yml"
        composite = b"runs:\n  using: composite\n  steps:\n    - run: echo fixture\n"
        manifests = {setup: composite, metrics: composite}
        entries = {file: f"100644 blob {'b' * 40}\t{file}\0".encode() for file in manifests}
        source = b"".join(entries.values())

        def identity(contents, *, action_tree=source, setup_action=composite):
            files = {**manifests, apple_slices.CI_WORKFLOW: contents, setup: setup_action}
            git_contents = {
                ("/usr/bin/git", "show", f"{revision}:{file}"): value
                for file, value in files.items()
            }

            def command(args, **kwargs):
                if args[0] == "/usr/bin/git":
                    return git_contents[tuple(args)]
                return run(args, **kwargs)

            with patch.object(apple_slices.subprocess, "check_output", side_effect=command):
                return apple_slices.release_workflow_identity(revision, action_tree)

        baseline = identity(workflow)
        self.assertIsNotNone(baseline)
        self.assertIsNone(identity(workflow, action_tree=source.replace(entries[setup], b"")))
        self.assertIsNone(
            identity(
                workflow,
                setup_action=b"runs:\n  using: composite\n"
                b"  steps:\n    - uses: owner/action@main\n",
            )
        )
        self.assertEqual(
            baseline,
            identity(
                workflow.replace(
                    b' && -n "$key" &&\n'
                    b"                -s Generated/RustSlices/build-inputs.json ]]; then",
                    b' && -n "$key" ]]; then',
                )
            ),
        )
        self.assertEqual(
            baseline,
            identity(workflow.replace(b"make private-live-mac-test", b"make changed-live")),
        )
        self.assertEqual(
            baseline, identity(workflow.replace(b"name: Rust lint", b"name: Rust checks"))
        )
        self.assertNotEqual(
            baseline,
            identity(
                workflow.replace(
                    b"bash scripts/apple/build-rust-apple.sh --slices\n",
                    b"bash scripts/apple/build-rust-apple.sh --slices --offline\n",
                )
            ),
        )
        self.assertNotEqual(
            baseline, identity(workflow.replace(b"CARGO_BUILD_JOBS: '3'", b"CARGO_BUILD_JOBS: '4'"))
        )
        self.assertNotEqual(
            baseline, identity(workflow.replace(b"NEXTEST_PROFILE: ci", b"NEXTEST_PROFILE: other"))
        )
        self.assertIsNone(identity(workflow.replace(b"name: Rust lint", b"name: &name Rust lint")))
        gated = identity(
            workflow.replace(
                b"apple-verify:\n",
                b"apple-verify:\n    needs: rust-lint\n"
                b"    if: ${{ !cancelled() && needs.rust-lint.outputs.app != 'false' }}\n",
            )
        )
        self.assertIsNotNone(gated)
        self.assertNotEqual(baseline, gated)
        for upstream_output in (
            b"    env:\n      KEY: ${{ needs.rust-lint.outputs.key }}\n",
            b"    env:\n      KEY: ${{ NEEDS['rust-lint'].outputs.key }}\n",
            b"    env:\n      KEY: ${{ toJSON(needs) }}\n",
            b"    runs-on: ${{ needs.rust-lint.outputs.runner }}\n",
        ):
            with self.subTest(upstream_output=upstream_output):
                self.assertIsNone(
                    identity(
                        workflow.replace(
                            b"apple-verify:\n    runs-on: macos-15\n",
                            b"apple-verify:\n    needs: rust-lint\n" + upstream_output,
                        )
                    )
                )
        self.assertIsNone(
            identity(
                workflow.replace(
                    b"          CARGO_BUILD_JOBS: '3'\n",
                    b"          CARGO_BUILD_JOBS: ${{ needs.rust-lint.outputs.jobs }}\n",
                )
            )
        )
        changed_publisher = identity(
            workflow.replace(b"path: Generated/RustSlices/", b"path: Generated/OtherSlices/")
        )
        self.assertIsNotNone(changed_publisher)
        self.assertNotEqual(baseline, changed_publisher)
        self.assertIsNone(
            identity(
                workflow.replace(
                    b"      - name: Retain the revision-bound release slices",
                    b"      - run: echo extra-step\n"
                    b"      - name: Retain the revision-bound release slices",
                )
            )
        )
        for original, changed in (
            (b"mode: stop\n          name: apple", b"mode: stop\n          name: changed"),
            (b"name: private-live-macos-${{ github.sha }}", b"name: changed-${{ github.sha }}"),
            (
                b"      - name: Stop CI resource metrics\n",
                b"      - uses: owner/action@" + b"0" * 40 + b"\n"
                b"      - name: Stop CI resource metrics\n",
            ),
            (
                b"      - name: Preserve protected Live macOS playback evidence\n",
                b"      - name: Preserve protected Live macOS playback evidence\n"
                b"        env:\n"
                b"          COMPILER_CONFIG_PATH: setup.json\n",
            ),
        ):
            with self.subTest(original=original):
                actual = identity(workflow.replace(original, changed))
                self.assertIsNotNone(actual)
                self.assertNotEqual(baseline, actual)
        self.assertIsNone(
            identity(
                workflow.replace(
                    b"      - name: Stop CI resource metrics\n",
                    b"      - uses: owner/action@main\n      - name: Stop CI resource metrics\n",
                )
            )
        )

    def test_repository_workflow_supports_release_slice_reuse(self):
        root = Path(__file__).resolve().parents[3]
        documents = {
            path.relative_to(root).as_posix(): path.read_text()
            for path in (
                root / apple_slices.CI_WORKFLOW,
                *sorted((root / ".github/actions").glob("*/action.y*ml")),
            )
        }
        parser = Path(apple_slices.__file__).with_name("apple-release-workflow.rb")
        try:
            run = subprocess.run(  # noqa: S603 - fixed system parser and tracked program
                ["/usr/bin/ruby", str(parser)],
                input=json.dumps(documents),
                capture_output=True,
                text=True,
                env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"},
                timeout=5,
                check=False,
            )
        except OSError:
            self.skipTest("System Ruby is unavailable")
        self.assertEqual(run.returncode, 0)
        self.assertIn("release-slices", run.stdout)

    def test_unavailable_or_unsupported_workflow_disables_reuse(self):
        with (
            patch.object(apple_slices, "require_bundled_inputs"),
            patch.object(apple_slices.subprocess, "check_output", return_value=b""),
            patch.object(apple_slices, "release_workflow_identity", return_value=None),
            self.assertRaisesRegex(ValueError, "requires a supported pinned workflow"),
        ):
            apple_slices.build_key("a" * 40, "b" * 64, release=True)

    def test_compiler_shadowed_on_path_forces_fresh_build(self):
        for compiler in ("cc", "clang"):
            with (
                self.subTest(compiler=compiler),
                patch.object(
                    apple_slices.shutil,
                    "which",
                    side_effect=lambda tool, shadowed=compiler: (
                        f"/opt/local/bin/{tool}" if tool == shadowed else f"/usr/bin/{tool}"
                    ),
                ),
                self.assertRaisesRegex(ValueError, f"requires the Apple system {compiler}$"),
            ):
                apple_slices.apple_compiler_versions()

    def test_rust_object_cache_key_changes_with_the_apple_compiler(self):
        with (
            patch.object(apple_slices, "require_bundled_inputs"),
            patch.object(
                apple_slices,
                "apple_compiler_versions",
                side_effect=[
                    {"cc": "Apple clang 17"},
                    {"cc": "Apple clang 17"},
                    {"cc": "Apple clang 18"},
                ],
            ),
        ):
            before = apple_slices.apple_compiler_key()
            self.assertEqual(before, apple_slices.apple_compiler_key())
            self.assertNotEqual(before, apple_slices.apple_compiler_key())


if __name__ == "__main__":
    unittest.main()
