import unittest
from contextlib import redirect_stdout
from io import StringIO

from report import STEPS, validate


class ReportTests(unittest.TestCase):
    def test_missing_enumeration_is_not_a_memory_measurement(self):
        sample = dict(
            beforeBytes=1,
            observerCount=2,
            scannerCount=2,
            observerBytes=3,
            bothBytes=4,
            releasedBytes=2,
        )
        with redirect_stdout(StringIO()), self.assertRaisesRegex(KeyError, "enumeratedBytes"):
            validate(dict(system="test", access="authorized", mode="memory", memory=sample))

    def test_missing_signals_are_observations_but_failed_cleanup_is_incomplete(self):
        rows = [
            dict(
                operation=op,
                before="a",
                after="b",
                history=[],
                callbacksMs=[],
                windowMs=3000,
                access="authorized",
            )
            for op in STEPS
        ]
        report = dict(
            system="test",
            access="authorized",
            mode="scripted",
            script=dict(asset="a", album="b", observations=rows),
        )
        with redirect_stdout(StringIO()) as output:
            validate(report)
            self.assertIn("full streamed scans", output.getvalue())
            self.assertIn("poll token", output.getvalue())
            rows[-1]["operationError"] = "denied"
            with self.assertRaisesRegex(ValueError, "denied"):
                validate(report)
