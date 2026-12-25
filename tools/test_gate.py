#!/usr/bin/env python3
"""Runs the workspace's tests, several test programs at a time.

`cargo test --workspace` runs its test programs one after another, and a program takes as long as its slowest test, so on a machine of
twelve threads most of them are idle most of the time (measured 2026-12-06: 4.6 of twelve threads busy on average, and 157 of the 248
programs finish in under a second while another waits for one test of a minute; `docs/test-suite.md` has the numbers). This builds the test
programs once (`cargo test --workspace --no-run`), then runs them from a pool, longest first:

- the programs that open a graphics device go one at a time, in a lane of their own beside the pool: the GPU tests take turns (`GPU_TURN` in
  `engine/renderer/tests/gpu_rendering.rs`: devices used at once have twice hung the development machine);
- the others run `--workers` at a time (default 4: in a simulation on the measured times, 3 to 6 are within 5 percent of the best).

It runs what `cargo test --workspace --no-fail-fast` runs, and the doc tests after it, and ends with what failed and the failing programs' output.
The times of the last run are kept in `target/test-gate-times.json`, to start the longest programs first the next time.

    python tools/test_gate.py                      the whole workspace
    python tools/test_gate.py -- --exclude renderer   arguments after -- go to cargo (to the build and to the doc tests)
    python tools/test_gate.py --workers 6 --skip-gpu

`VOX_REQUIRE_GPU=1` is passed on as it is in the environment (set it for the real gate, as for `cargo test`). CI keeps `cargo test --workspace`.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time

# Test programs that open a graphics device, as paths from the workspace root. Never two of these at once.
GPU_PROGRAMS = (
    "engine/renderer/tests/gpu_rendering.rs",
    "games/voxunami_2048/tests/pictures.rs",
    "games/voxunami_cave/tests/daylight.rs",
    "games/voxunami_cave/tests/level_detail.rs",
    "games/voxunami_cave/tests/material_screenshot.rs",
    "games/voxunami_cave/tests/multiscale_modes.rs",
    "games/voxunami_cave/tests/pictures.rs",
    "games/voxunami_cave/tests/screen.rs",
    "games/voxunami_cave/tests/ships.rs",
)
# What in a test program's source opens a device (used to check the list above, not to make it).
DEVICE_CALLS = re.compile(r"all_physical_adapters\(|GraphicsContext::(headless|new|with_adapter)\(|request_adapter\(|request_device\(")
TIMES_FILE = os.path.join("target", "test-gate-times.json")
# Where no earlier run is known (a fresh checkout) these start first: the longest programs of 2026-12-06 (docs/test-suite.md), longest first.
LONGEST_PROGRAMS = (
    "engine/world_view/tests/lod.rs",
    "games/voxunami_cave/tests/golden_session.rs",
    "games/voxunami_cave/tests/ship_parity.rs",
    "games/voxunami_cave/tests/multiscale.rs",
    "games/voxunami_cave/tests/play.rs",
    "games/voxunami_cave/tests/docking.rs",
    "engine/world_view/tests/coarse_agreement.rs",
    "games/voxunami_cave/src/lib.rs",
    "engine/coarse_cells/tests/progressive_swaps.rs",
    "games/voxunami_cave/tests/group_goes_on_a_rail.rs",
)


def kill_tree(process):
    """Ends a test program and anything it started."""
    if os.name == "nt":
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(process.pid)], capture_output=True)
    else:
        import signal

        os.killpg(process.pid, signal.SIGKILL)


def clipped(output, width=300, keep=8000):
    """The end of a program's output with long lines cut: a failed picture comparison prints both pictures, which would bury the message."""
    lines = [line if len(line) <= width else f"{line[:width]} ... ({len(line)} characters)" for line in output.splitlines()]
    return "\n".join(lines)[-keep:]


def test_programs(workspace, cargo_arguments):
    """Builds every test program and lists them: dictionaries of executable, directory (the package's, where cargo runs it), source."""
    build = subprocess.run(
        ["cargo", "test", "--workspace", "--no-run", "--message-format=json-render-diagnostics", *cargo_arguments],
        cwd=workspace, stdout=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")
    if build.returncode != 0:
        sys.exit("[gate] the build failed")
    programs = {}
    for line in build.stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") == "compiler-artifact" and message.get("executable") and message["profile"].get("test"):
            source = os.path.relpath(message["target"]["src_path"], workspace).replace("\\", "/")
            programs[message["executable"]] = {
                "executable": message["executable"],
                "directory": os.path.dirname(message["manifest_path"]),
                "source": source,
                "name": os.path.basename(message["executable"]).rsplit(".", 1)[0],
            }
    return list(programs.values())


def source_text(workspace, source):
    """The program's entry file and the modules beside it (`tests/name/` for `tests/name.rs`)."""
    path = os.path.join(workspace, source)
    texts = [open(path, encoding="utf-8", errors="replace").read()]
    folder = path[:-3] if path.endswith(".rs") else ""
    if os.path.basename(path) == "main.rs":
        folder = os.path.dirname(path)
    if folder and os.path.isdir(folder):
        for root, _, files in os.walk(folder):
            texts += [open(os.path.join(root, name), encoding="utf-8", errors="replace").read() for name in files if name.endswith(".rs")]
    return "\n".join(texts)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--workers", type=int, default=max(1, min(4, (os.cpu_count() or 4) // 3)), help="programs run at once, besides the graphics lane")
    parser.add_argument("--threads", type=int, default=0, help="--test-threads for every program (0: each program's own default, the machine's threads)")
    parser.add_argument("--timeout", type=int, default=2400, help="seconds after which a program is killed and counted as failed")
    parser.add_argument("--skip-gpu", action="store_true", help="leave the graphics programs out")
    parser.add_argument("--only-gpu", action="store_true", help="run only the graphics programs")
    parser.add_argument("--no-doc", action="store_true", help="leave the doc tests out")
    parser.add_argument("cargo_arguments", nargs="*", help="after --: arguments for cargo")
    options = parser.parse_args()

    workspace = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    began = time.time()
    programs = test_programs(workspace, options.cargo_arguments)
    built = time.time()
    print(f"[gate] built {len(programs)} test programs in {built - began:.0f} s", flush=True)

    # The list of graphics programs against the sources: a program that opens a device and is not listed goes in the lane all the same.
    listed = set(GPU_PROGRAMS)
    for program in programs:
        program["gpu"] = program["source"] in listed
        if not program["gpu"] and program["source"].startswith(("engine/", "games/", "launcher/", "plugins/")):
            if "/tests/" in program["source"] and DEVICE_CALLS.search(source_text(workspace, program["source"])):
                print(f"[gate] WARNING: {program['source']} opens a graphics device and is not in GPU_PROGRAMS (tools/test_gate.py); "
                      f"it is run in the graphics lane now, add it to the list", flush=True)
                program["gpu"] = True

    try:
        earlier = json.load(open(os.path.join(workspace, TIMES_FILE)))
    except (OSError, ValueError):
        earlier = {}
    def expected_seconds(program):
        if program["source"] in earlier:
            return earlier[program["source"]]
        if program["source"] in LONGEST_PROGRAMS:
            return 10000 - LONGEST_PROGRAMS.index(program["source"])
        return 0

    programs.sort(key=lambda program: -expected_seconds(program))
    if options.skip_gpu:
        programs = [program for program in programs if not program["gpu"]]
    if options.only_gpu:
        programs = [program for program in programs if program["gpu"]]
    lanes = {True: [program for program in programs if program["gpu"]], False: [program for program in programs if not program["gpu"]]}
    threads = ["--test-threads", str(options.threads)] if options.threads else []

    lock = threading.Lock()
    results = []  # (seconds, source, exit code)
    failures = []
    totals = {"passed": 0, "failed": 0, "ignored": 0}

    def run(program):
        started = time.time()
        # The graphics lane is a chain of small steps, each waiting for the one before: starved of a core by the pool it took twice as long as
        # alone (895 s against 470 s, measured), and it is the last to finish. It asks for about one core, so on Windows it gets the first.
        priority = subprocess.ABOVE_NORMAL_PRIORITY_CLASS if os.name == "nt" and program["gpu"] else 0
        # The output goes to a file and the wait is for the process, not for the end of a pipe: a test that leaves a process behind (a server it
        # started) would hold a pipe open and keep the gate waiting, which cargo, giving the program the terminal, does not suffer.
        with tempfile.TemporaryFile() as output_file:
            note = ""
            try:
                process = subprocess.Popen([program["executable"], *threads], cwd=program["directory"], stdout=output_file,
                                           stderr=subprocess.STDOUT, start_new_session=(os.name != "nt"), creationflags=priority)
            except OSError as error:
                # The program may be gone since the build (a `cargo clean` while the gate ran, 2026-12-22). Raised from here the error ended
                # the worker thread, and the run passed with most of its programs never started.
                note = f"[gate] could not be started: {error}\n"
                code = -1
            else:
                try:
                    code = process.wait(timeout=options.timeout)
                except subprocess.TimeoutExpired:
                    kill_tree(process)
                    process.wait()
                    note = f"\n[gate] killed after {options.timeout} s\n"
                    code = -1
            output_file.seek(0)
            output = output_file.read().decode("utf-8", errors="replace") + note
        seconds = time.time() - started
        with lock:
            for passed, failed, ignored in re.findall(r"(\d+) passed; (\d+) failed; (\d+) ignored", output):
                totals["passed"] += int(passed)
                totals["failed"] += int(failed)
                totals["ignored"] += int(ignored)
            results.append((seconds, program["source"], code))
            if code != 0:
                failures.append((program["source"], output))
            if code != 0 or seconds >= 30:
                print(f"[gate] {'FAILED' if code else 'done'}: {program['source']} ({program['name']}) in {seconds:.0f} s", flush=True)

    def work(queue, queue_lock):
        while True:
            with queue_lock:
                if not queue:
                    return
                program = queue.pop(0)
            run(program)

    pool_lock = threading.Lock()
    to_run = sum(len(queue) for queue in lanes.values())
    workers = [threading.Thread(target=work, args=(lanes[True], threading.Lock()))]
    workers += [threading.Thread(target=work, args=(lanes[False], pool_lock)) for _ in range(max(1, options.workers))]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    ran = time.time()
    # Whatever else ends a worker early: a run that left programs out has not passed.
    if len(results) != to_run:
        failures.append(("the gate itself", f"{to_run - len(results)} of {to_run} test programs were never run"))

    doc_seconds = 0
    if not options.no_doc and not options.only_gpu and not any(argument in ("--test", "--lib", "--bins") for argument in options.cargo_arguments):
        doc = subprocess.run(["cargo", "test", "--workspace", "--doc", *options.cargo_arguments], cwd=workspace, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
        doc_seconds = time.time() - ran
        for passed, failed, ignored in re.findall(r"(\d+) passed; (\d+) failed; (\d+) ignored", doc.stdout):
            totals["passed"] += int(passed)
            totals["failed"] += int(failed)
            totals["ignored"] += int(ignored)
        if doc.returncode != 0:
            failures.append(("doc tests", doc.stdout))

    try:
        os.makedirs(os.path.join(workspace, "target"), exist_ok=True)
        times = {source: seconds for seconds, source, _ in results}
        json.dump(times, open(os.path.join(workspace, TIMES_FILE), "w"), indent=1, sort_keys=True)
    except OSError:
        pass

    slowest = sorted(results, reverse=True)[:5]
    print(f"[gate] slowest: " + ", ".join(f"{os.path.basename(source)[:-3]} {seconds:.0f} s" for seconds, source, _ in slowest), flush=True)
    print(f"[gate] {len(results)} programs: {totals['passed']} tests passed, {totals['failed']} failed, {totals['ignored']} ignored; "
          f"build {built - began:.0f} s, run {ran - built:.0f} s ({options.workers} at a time and the graphics lane), doc tests {doc_seconds:.0f} s, "
          f"all {time.time() - began:.0f} s", flush=True)
    for source, output in failures:
        print(f"\n===== FAILED: {source} =====\n{clipped(output)}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
