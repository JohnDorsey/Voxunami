"""Leaves one processor core to Vintage Story while the tests run (`test_gate.py`; asked for by the owner, who plays while they do).

The gate puts itself in a Windows job object, so that everything it starts is in it too (cargo, the compiler, the test programs and what they
start). Every few seconds it looks whether the game is running, and the job's processor mask follows: without one whole core (both of its
logical processors) while it is, all of them again when it has closed. That reaches programs already running, so the game may be started or
closed in the middle of a run. Elsewhere than on Windows nothing is done.

Tests: `python tools/spare_core_test.py`.
"""

import csv
import ctypes
import os
import subprocess
import threading
import time

# The programs that count as the game, in lower case: it and its dedicated server.
GAME_PROGRAMS = ("vintagestory.exe", "vintagestoryserver.exe")
LOOK_EVERY_SECONDS = 10


def mask_without_one_core(allowed, cores):
    """`allowed` (a bit for each logical processor) without the last of `cores` (a mask each) it has any of; unchanged if that left none."""
    usable = [core for core in cores if core & allowed]
    if not usable:
        return allowed
    return allowed & ~max(usable) or allowed


def game_is_in(listing):
    """Whether the output of `tasklist /FO CSV /NH` names the game."""
    return any(row and row[0].lower() in GAME_PROGRAMS for row in csv.reader(listing.splitlines()))


def game_is_running():
    listing = subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True, errors="replace", check=True, timeout=30)
    return game_is_in(listing.stdout)


def count(mask):
    return bin(mask).count("1")


class Sparer:
    """Keeps the processor mask in step with whether the game is running. `apply` is called only when it changes."""

    def __init__(self, is_running, apply, full_mask, spared_mask, say):
        self.is_running = is_running
        self.apply = apply
        self.full_mask = full_mask
        self.spared_mask = spared_mask
        self.say = say
        self.sparing = False

    def look(self):
        try:
            running = self.is_running()
            if running == self.sparing:
                return
            self.apply(self.spared_mask if running else self.full_mask)
        except (OSError, subprocess.SubprocessError):
            return  # as it was; the next look tries again
        self.sparing = running
        if running:
            self.say(f"Vintage Story is running: leaving it a core (using {count(self.spared_mask)} of {count(self.full_mask)} logical processors)")
        else:
            self.say(f"Vintage Story has closed: using all {count(self.full_mask)} logical processors again")


def kernel32():
    from ctypes import wintypes

    library = ctypes.WinDLL("kernel32", use_last_error=True)
    library.GetCurrentProcess.restype = wintypes.HANDLE
    library.GetCurrentProcess.argtypes = []
    library.GetProcessAffinityMask.argtypes = [wintypes.HANDLE, ctypes.POINTER(ctypes.c_size_t), ctypes.POINTER(ctypes.c_size_t)]
    library.GetLogicalProcessorInformation.argtypes = [ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD)]
    library.CreateJobObjectW.restype = wintypes.HANDLE
    library.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
    library.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    library.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
    return library


def failed():
    return ctypes.WinError(ctypes.get_last_error())


def allowed_mask(process=None):
    """The logical processors a process may run on: this one, or a `subprocess.Popen`."""
    library = kernel32()
    handle = library.GetCurrentProcess() if process is None else int(process._handle)
    own, system = ctypes.c_size_t(), ctypes.c_size_t()
    if not library.GetProcessAffinityMask(handle, ctypes.byref(own), ctypes.byref(system)):
        raise failed()
    return own.value


def core_masks():
    """For each physical core, the mask of its logical processors."""
    from ctypes import wintypes

    class Information(ctypes.Structure):  # SYSTEM_LOGICAL_PROCESSOR_INFORMATION
        _fields_ = [("mask", ctypes.c_size_t), ("relationship", ctypes.c_int), ("details", ctypes.c_uint64 * 2)]

    processor_core = 0  # RelationProcessorCore
    library = kernel32()
    length = wintypes.DWORD(0)
    library.GetLogicalProcessorInformation(None, ctypes.byref(length))  # fails, and says how long the answer is
    entries = (Information * (length.value // ctypes.sizeof(Information)))()
    if not library.GetLogicalProcessorInformation(entries, ctypes.byref(length)):
        raise failed()
    return [entry.mask for entry in entries if entry.relationship == processor_core]


def limit_this_process_and_its_children():
    """Puts this process in a new job object and gives back a function that sets the processors of everything in it."""
    from ctypes import wintypes

    class BasicLimits(ctypes.Structure):  # JOBOBJECT_BASIC_LIMIT_INFORMATION
        _fields_ = [
            ("per_process_time", ctypes.c_int64),
            ("per_job_time", ctypes.c_int64),
            ("flags", wintypes.DWORD),
            ("minimum_working_set", ctypes.c_size_t),
            ("maximum_working_set", ctypes.c_size_t),
            ("active_processes", wintypes.DWORD),
            ("affinity", ctypes.c_size_t),
            ("priority_class", wintypes.DWORD),
            ("scheduling_class", wintypes.DWORD),
        ]

    basic_limits, limit_affinity = 2, 0x10  # JobObjectBasicLimitInformation, JOB_OBJECT_LIMIT_AFFINITY
    library = kernel32()
    job = library.CreateJobObjectW(None, None)
    if not job or not library.AssignProcessToJobObject(job, library.GetCurrentProcess()):
        raise failed()

    def limit(mask):
        limits = BasicLimits(flags=limit_affinity, affinity=mask)
        if not library.SetInformationJobObject(job, basic_limits, ctypes.byref(limits), ctypes.sizeof(limits)):
            raise failed()

    return limit


def follow_the_game(say):
    """Spares a core whenever the game is running, from now until this process ends. Call it before starting what is to be limited."""
    if os.name != "nt":
        return
    try:
        full = allowed_mask()
        spared = mask_without_one_core(full, core_masks())
        if spared == full:
            return
        sparer = Sparer(game_is_running, limit_this_process_and_its_children(), full, spared, say)
    except OSError as error:
        say(f"WARNING: cannot spare a core for Vintage Story ({error})")
        return
    sparer.look()

    def keep_looking():
        while True:
            time.sleep(LOOK_EVERY_SECONDS)
            sparer.look()

    threading.Thread(target=keep_looking, daemon=True).start()
