#!/usr/bin/env python3
"""Tests of `spare_core.py`: `python tools/spare_core_test.py`. Those of the real thing are for Windows and are skipped elsewhere."""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest

import spare_core

# Six cores of two logical processors each, as the development machine has.
SIX_CORES = [0b11 << (2 * core) for core in range(6)]
ALL_TWELVE = 0xFFF


class MaskWithoutOneCore(unittest.TestCase):
    def test_both_logical_processors_of_the_last_core_are_left_out(self):
        self.assertEqual(spare_core.mask_without_one_core(ALL_TWELVE, SIX_CORES), 0x3FF)

    def test_the_order_the_cores_are_listed_in_does_not_matter(self):
        self.assertEqual(spare_core.mask_without_one_core(ALL_TWELVE, list(reversed(SIX_CORES))), 0x3FF)

    def test_a_core_that_may_not_be_used_anyway_is_not_the_one_spared(self):
        self.assertEqual(spare_core.mask_without_one_core(0x0FF, SIX_CORES), 0x03F)

    def test_the_only_core_is_never_taken(self):
        self.assertEqual(spare_core.mask_without_one_core(0b11, SIX_CORES), 0b11)

    def test_where_the_cores_are_not_known_nothing_changes(self):
        self.assertEqual(spare_core.mask_without_one_core(ALL_TWELVE, []), ALL_TWELVE)


class FindingTheGame(unittest.TestCase):
    def listing(self, *names):
        return "".join(f'"{name}","{1000 + index}","Console","1","12,345 K"\n' for index, name in enumerate(names))

    def test_the_game_is_found_whatever_the_case_of_its_name(self):
        self.assertTrue(spare_core.game_is_in(self.listing("explorer.exe", "Vintagestory.exe")))
        self.assertTrue(spare_core.game_is_in(self.listing("VINTAGESTORY.EXE")))

    def test_its_dedicated_server_counts(self):
        self.assertTrue(spare_core.game_is_in(self.listing("VintagestoryServer.exe")))

    def test_programs_that_come_with_it_or_are_named_like_it_do_not(self):
        self.assertFalse(spare_core.game_is_in(self.listing("VSCrashReporter.exe", "ModMaker.exe", "Vintagestory.exe.bak", "notVintagestory.exe")))

    def test_nothing_listed_is_no_game(self):
        self.assertFalse(spare_core.game_is_in(""))


class Following(unittest.TestCase):
    """The decision, with the game and the processors stood in for."""

    def setUp(self):
        self.running = False
        self.applied = []
        self.said = []
        self.sparer = spare_core.Sparer(lambda: self.running, self.applied.append, ALL_TWELVE, 0x3FF, self.said.append)

    def test_without_the_game_nothing_is_changed_or_said(self):
        self.sparer.look()
        self.assertEqual((self.applied, self.said), ([], []))

    def test_a_core_is_spared_when_the_game_starts_and_taken_back_when_it_closes(self):
        for self.running in (False, True, True, False, False, True):
            self.sparer.look()
        self.assertEqual(self.applied, [0x3FF, ALL_TWELVE, 0x3FF])
        self.assertEqual(len(self.said), 3)
        self.assertIn("10 of 12", self.said[0])
        self.assertIn("all 12", self.said[1])

    def test_a_look_that_fails_keeps_things_as_they_are(self):
        self.running = True
        self.sparer.look()

        def broken():
            raise OSError("no list of processes")

        self.sparer.is_running = broken
        self.sparer.look()
        self.assertEqual(self.applied, [0x3FF])


@unittest.skipUnless(os.name == "nt", "Windows only")
class OnThisMachine(unittest.TestCase):
    def test_every_logical_processor_is_in_exactly_one_core(self):
        cores = spare_core.core_masks()
        self.assertEqual(sum(bin(mask).count("1") for mask in cores), os.cpu_count())
        together = 0
        for mask in cores:
            self.assertEqual(together & mask, 0)
            together |= mask

    def test_a_program_with_the_games_name_is_seen_while_it_runs(self):
        if spare_core.game_is_running():
            self.skipTest("the game itself is running")
        with tempfile.TemporaryDirectory() as folder:
            stand_in = os.path.join(folder, "Vintagestory.exe")
            shutil.copy(os.path.join(os.environ["SystemRoot"], "System32", "PING.EXE"), stand_in)
            process = subprocess.Popen([stand_in, "-n", "30", "127.0.0.1"], stdout=subprocess.DEVNULL)
            try:
                self.assertTrue(spare_core.game_is_running())
            finally:
                process.kill()
                process.wait()
        self.assertFalse(spare_core.game_is_running())

    def test_a_change_reaches_programs_already_running_and_ones_started_later(self):
        # In a process of its own: what limits a process stays with it until it ends.
        script = """
import subprocess, sys
import spare_core
full = spare_core.allowed_mask()
fewer = spare_core.mask_without_one_core(full, spare_core.core_masks())
limit = spare_core.limit_this_process_and_its_children()
sleeper = [sys.executable, "-c", "import time; time.sleep(30)"]
before = subprocess.Popen(sleeper)
limit(fewer)
after = subprocess.Popen(sleeper)
seen = [spare_core.allowed_mask(before), spare_core.allowed_mask(after), spare_core.allowed_mask()]
limit(full)
seen += [spare_core.allowed_mask(before), spare_core.allowed_mask(after), spare_core.allowed_mask()]
before.kill(); after.kill()
assert fewer != full, "this machine has one core"
assert seen == [fewer] * 3 + [full] * 3, (full, fewer, seen)
"""
        result = subprocess.run([sys.executable, "-c", script], cwd=os.path.dirname(os.path.abspath(__file__)), capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
