"""Ensure checker failures cannot masquerade as model-checking evidence."""

import importlib.util
import os
import re
import subprocess
import sys
import tempfile
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Event, current_thread
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "transfer_model", Path(__file__).parents[1] / "check_transfer_model.py"
)
MODEL = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODEL)


def sleep_with_pid_file(pid_file):
    return (
        "import os, time; from pathlib import Path; "
        f"pid_file = Path({str(pid_file)!r}); "
        "pending = pid_file.with_suffix('.pending'); "
        "pending.write_text(str(os.getpid())); "
        "pending.replace(pid_file); time.sleep(30)"
    )


class ModelVerdictTests(unittest.TestCase):
    def test_timeout_terminates_the_checker_process(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            pid_file = directory / "pid"
            code = sleep_with_pid_file(pid_file)
            with (
                (directory / "output").open("w") as output,
                self.assertRaises(subprocess.TimeoutExpired),
            ):
                MODEL.run_checker([sys.executable, "-c", code], directory, output, timeout=2)
            self.assertTrue(pid_file.exists())
            with self.assertRaises(ProcessLookupError):
                os.kill(int(pid_file.read_text()), 0)

    def test_cancelled_checker_terminates_its_process(self):
        cancelled = Event()
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            pid_file = directory / "pid"
            code = sleep_with_pid_file(pid_file)
            with (directory / "output").open("w") as output, ThreadPoolExecutor() as pool:
                result = pool.submit(
                    MODEL.run_checker,
                    [sys.executable, "-c", code],
                    directory,
                    output,
                    cancellation=cancelled,
                )
                try:
                    deadline = time.monotonic() + 3
                    while not pid_file.exists() and time.monotonic() < deadline:
                        time.sleep(0.02)
                    self.assertTrue(pid_file.exists())
                finally:
                    cancelled.set()
                with self.assertRaises(InterruptedError):
                    result.result(timeout=5)
            with self.assertRaises(ProcessLookupError):
                os.kill(int(pid_file.read_text()), 0)

    def test_control_checks_follow_all_safety_checks(self):
        model = Path("model.qnt")
        cases = [
            (model, "step", "one", "passed", "safety"),
            (model, "unsafeStep", "one", "counterexample", "control"),
            (model, "step", "two", "passed", "safety"),
        ]
        invoking_thread = current_thread()
        for failure in (None, "one", "two"):
            with self.subTest(failure=failure):

                def checker(step, invariant, _directory, _model, *, cancellation, failed=failure):
                    self.assertFalse(cancellation.is_set())
                    if step == "step" and invariant == "one":
                        self.assertEqual(current_thread(), invoking_thread)
                    if invariant == failed:
                        return {"verdict": "tool_failure"}
                    return {"verdict": "counterexample" if step == "unsafeStep" else "passed"}

                with (
                    tempfile.TemporaryDirectory() as temporary,
                    patch.object(MODEL, "check", side_effect=checker) as run,
                ):
                    results = MODEL.run_cases(cases, Path(temporary))
                if failure == "one":
                    run.assert_called_once()
                    self.assertEqual([result["verdict"] for result in results], ["tool_failure"])
                    continue
                self.assertEqual(
                    {call.args[:2] for call in run.call_args_list[:2]},
                    {("step", "one"), ("step", "two")},
                )
                if failure:
                    self.assertEqual(run.call_count, 2)
                    self.assertEqual(
                        [result["verdict"] for result in results], ["passed", "tool_failure"]
                    )
                else:
                    self.assertEqual(run.call_args_list[2].args[0], "unsafeStep")
                    self.assertEqual(
                        [result["verdict"] for result in results],
                        ["passed", "counterexample", "passed"],
                    )

    def test_active_cases_do_not_reuse_a_reserved_port(self):
        with patch.object(MODEL, "free_port", side_effect=[51035, 51035, 51036, 51035]):
            with MODEL.reserve_port() as first, MODEL.reserve_port() as second:
                self.assertEqual((first, second), (51035, 51036))
            with MODEL.reserve_port() as available:
                self.assertEqual(available, 51035)

    def test_exhausted_port_reservation_keeps_a_failure_receipt(self):
        with (
            tempfile.TemporaryDirectory() as temporary,
            patch.object(MODEL, "free_port", return_value=51035) as free,
            patch.object(MODEL, "run_checker") as run,
            MODEL.reserve_port(),
        ):
            result = MODEL.check("step", "safety", Path(temporary))
            self.assertTrue(Path(result["log"]).is_file())
        run.assert_not_called()
        self.assertEqual(free.call_count, 33)
        self.assertEqual(result["verdict"], "tool_failure")
        self.assertIn("Could not allocate a distinct Apalache server port", result["failure"])
        self.assertIsNone(result["command"])
        self.assertEqual(
            result["attempts"], [{"port": None, "exit_code": -1, "log": result["log"]}]
        )

    def test_timeout_is_reported_as_a_tool_failure(self):
        with (
            tempfile.TemporaryDirectory() as temporary,
            patch.object(
                MODEL, "run_checker", side_effect=subprocess.TimeoutExpired(["quint"], 600)
            ),
        ):
            result = MODEL.check("step", "safety", Path(temporary))
        self.assertEqual(result["verdict"], "tool_failure")
        self.assertIn("timed out", result["failure"])
        self.assertIsNone(result["states"])

    def test_retries_apalache_bind_collision_and_keeps_both_logs(self):
        collision = (
            "Error while starting Apalache server: Failed to bind to address "
            "0.0.0.0/0.0.0.0:51035: Address already in use E@08:51:35.186\n"
        )

        def checker(command, _directory, output, *, cancellation):
            endpoint = command[command.index("--server-endpoint") + 1]
            if endpoint == "127.0.0.1:51035":
                output.write(collision)
                return 1
            self.assertEqual(endpoint, "127.0.0.1:51036")
            output.write(
                "Model checking completed. No error has been found.\n"
                "20 states generated, 12 distinct states found, 0 states left on queue.\n"
                "[ok] No violation found\n"
            )
            return 0

        with (
            tempfile.TemporaryDirectory() as temporary,
            patch.object(MODEL, "free_port", side_effect=[51035, 51036]),
            patch.object(MODEL, "run_checker", side_effect=checker) as run,
        ):
            result = MODEL.check("step", "safety", Path(temporary))
            self.assertEqual(run.call_count, 2)
            self.assertEqual([entry["port"] for entry in result["attempts"]], [51035, 51036])
            self.assertEqual(Path(result["attempts"][0]["log"]).read_text(), collision)
            self.assertEqual(result["log"], result["attempts"][1]["log"])
            self.assertEqual(result["verdict"], "passed")

    def test_different_port_error_is_returned_without_a_retry(self):
        def checker(_command, _directory, output, *, cancellation):
            output.write(
                "Error while starting Apalache server: Failed to bind to address "
                "0.0.0.0/0.0.0.0:51035: Address already in use E@08:51:35.186\n"
            )
            return 1

        with (
            tempfile.TemporaryDirectory() as temporary,
            patch.object(MODEL, "free_port", return_value=51036),
            patch.object(MODEL, "run_checker", side_effect=checker) as run,
        ):
            result = MODEL.check("step", "safety", Path(temporary))
        run.assert_called_once()
        self.assertEqual(result["verdict"], "tool_failure")

    def test_repeated_bind_collision_stops_with_a_tool_failure(self):
        def checker(command, _directory, output, *, cancellation):
            port = command[command.index("--server-endpoint") + 1].rsplit(":", 1)[1]
            output.write(
                "Error while starting Apalache server: Failed to bind to address "
                f"0.0.0.0/0.0.0.0:{port}: Address already in use\n"
            )
            return 1

        with (
            tempfile.TemporaryDirectory() as temporary,
            patch.object(MODEL, "free_port", side_effect=[51035, 51036, 51037]),
            patch.object(MODEL, "run_checker", side_effect=checker) as run,
        ):
            result = MODEL.check("step", "safety", Path(temporary))
        self.assertEqual(run.call_count, 3)
        self.assertEqual(len(result["attempts"]), 3)
        self.assertEqual(result["verdict"], "tool_failure")

    def test_final_summary_overrides_intermediate_queue_progress(self):
        def completed(_command, _directory, output, *, cancellation):
            output.write(
                "10 states generated, 8 distinct states found, 2 states left on queue.\n"
                "Model checking completed. No error has been found.\n"
                "20 states generated, 12 distinct states found, 0 states left on queue.\n"
                "[ok] No violation found\n"
            )
            return 0

        with (
            tempfile.TemporaryDirectory() as temporary,
            patch.object(MODEL, "run_checker", side_effect=completed),
        ):
            result = MODEL.check("step", "safety", Path(temporary))
        self.assertEqual(result["verdict"], "passed")
        self.assertEqual(result["states"], [20, 12, 0])

    def test_control_names_and_properties_exist_in_the_model(self):
        source = MODEL.MODEL.read_text()
        safety = re.search(r"val safety = all \{([^}]+)\}", source).group(1)
        for step, invariant in MODEL.CONTROLS:
            with self.subTest(step=step):
                self.assertRegex(source, rf"action {step} =")
                self.assertRegex(source, rf"val {invariant} =")
                self.assertRegex(safety, rf"\b{invariant}\b")

    def test_overlap_control_and_positive_witness_are_distinct(self):
        source = MODEL.OVERLAP_MODEL.read_text()
        self.assertIn("action unsafeOverlapStep =", source)
        safety = re.search(r"val safety = all \{([^}]+)\}", source).group(1)
        self.assertIn("noOverlappingDeletion", safety)
        self.assertNotIn("independentScopesNeverBothSubmitted", safety)
        self.assertIn("val independentScopesNeverBothSubmitted =", source)

    def test_model_phase_domain_matches_the_application(self):
        domain = (MODEL.ROOT / "crates/suwop-catalog/src/model.rs").read_text()
        variants = re.search(r"pub enum TransferPhase \{([^}]+)\}", domain).group(1)
        actual = set(re.findall(r"^\s*(\w+),", variants, re.MULTILINE))
        phase_set = re.search(
            r"Set\(([^\n]+)\)\.contains\(s\.phase\)",
            MODEL.MODEL.read_text().split("val typeOK =", 1)[1],
        ).group(1)
        modeled = set(re.findall(r'"(\w+)"', phase_set))
        self.assertEqual(modeled, actual)

    def test_metadata_control_and_positive_witness_are_distinct(self):
        source = MODEL.METADATA_MODEL.read_text()
        self.assertIn("action unsafeFirstSourceStep =", source)
        self.assertIn("val everyOriginalPreserved =", source)
        self.assertIn("val differingSourcesNeverAuthorized =", source)

    def test_tool_failure_is_not_a_counterexample(self):
        for output in (
            "error: parsing failed",
            "java.lang.UnsupportedClassVersionError",
            "error: found a counterexample",
            "[violation] Found an issue\nState 1: <Initial predicate>",
        ):
            with self.subTest(output=output):
                self.assertEqual(MODEL.classify(1, output), "tool_failure")

    def test_only_a_real_invariant_trace_is_a_counterexample(self):
        output = (
            "Error: Invariant q_inv is violated.\n"
            "State 1: <Initial predicate>\n[violation] Found an issue"
        )
        self.assertEqual(MODEL.classify(1, output), "counterexample")
        self.assertEqual(MODEL.classify(0, output), "tool_failure")

    def test_simulation_or_partial_search_is_not_an_exhaustive_pass(self):
        for output in (
            "[ok] No violation found",
            "Model checking completed. No error has been found.\n[ok] No violation found",
        ):
            with self.subTest(output=output):
                self.assertEqual(MODEL.classify(0, output), "tool_failure")
        complete = (
            "Model checking completed. No error has been found.\n"
            "331 states found, 0 states left on queue.\n[ok] No violation found"
        )
        self.assertEqual(MODEL.classify(0, complete), "passed")
        self.assertEqual(MODEL.classify(1, complete), "tool_failure")
        for queued in ("10", "100", "1,000"):
            with self.subTest(queued=queued):
                self.assertEqual(
                    MODEL.classify(0, complete.replace("0 states left", f"{queued} states left")),
                    "tool_failure",
                )


if __name__ == "__main__":
    unittest.main()
