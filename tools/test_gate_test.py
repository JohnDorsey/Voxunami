#!/usr/bin/env python3
"""Tests of the test gate (`python tools/test_gate_test.py`): a run in which a test program never ran must not pass."""

import contextlib
import io
import os
import sys
import tempfile
import threading
import unittest
from unittest import mock

import test_gate


def run_gate(programs):
    """The gate over `programs` (no build, no doc tests): its exit code and what it printed."""
    printed = io.StringIO()
    with tempfile.TemporaryDirectory() as folder:
        times_file = os.path.join(folder, "times.json")
        with mock.patch.object(test_gate, "test_programs", lambda workspace, cargo_arguments: programs), \
                mock.patch.object(test_gate, "TIMES_FILE", times_file), \
                mock.patch.object(sys, "argv", ["test_gate.py", "--no-doc"]), \
                contextlib.redirect_stdout(printed):
            try:
                test_gate.main()
            except SystemExit as end:
                return end.code, printed.getvalue()
    raise AssertionError("the gate did not exit")


def program(name, executable):
    return {"executable": executable, "directory": os.getcwd(), "source": f"nowhere/{name}.rs", "name": name}


class UnrunPrograms(unittest.TestCase):
    def test_a_program_that_is_gone_since_the_build_is_a_failure_and_the_others_still_run(self):
        missing = [program(f"gone{index}", os.path.join(os.getcwd(), f"no-such-program-{index}.exe")) for index in range(12)]
        code, printed = run_gate(missing)
        self.assertEqual(code, 1, printed)
        self.assertIn("12 programs:", printed)
        for index in range(12):
            self.assertIn(f"FAILED: nowhere/gone{index}.rs", printed)
        self.assertIn("could not be started", printed)

    def test_a_worker_that_dies_does_not_leave_a_passing_run(self):
        with mock.patch.object(test_gate.subprocess, "Popen", side_effect=RuntimeError("the worker dies")), \
                mock.patch.object(threading, "excepthook", lambda arguments: None):
            code, printed = run_gate([program("first", sys.executable), program("second", sys.executable)])
        self.assertEqual(code, 1, printed)
        self.assertIn("2 of 2 test programs were never run", printed)


if __name__ == "__main__":
    unittest.main()
