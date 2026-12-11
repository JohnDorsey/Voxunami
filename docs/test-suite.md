# The test suite's time

How long the gate takes, why, and how to run it faster. **Measured 2026-12-06** on the development machine (Windows 10, Ryzen 5 7600X with 6
cores and 12 threads, 31 GB, the dev profile, `VOX_REQUIRE_GPU=1`, four graphics adapters). What was read from the code and not measured is marked
*believed*. The method is at the end, so that the numbers can be taken again.

## Running it

`cargo test --workspace --no-fail-fast` is the check, and CI runs `cargo test --workspace`. On the development machine
`python tools/test_gate.py` runs **the same tests** (4,552 passed and 8 ignored, doc tests included) several test programs at a time:

| | wall time | conditions |
|---|---|---|
| `cargo test --workspace`, before this change | **about 40 min** (the owner's figure) | 42.4 min measured (21.3 + 21.1) with other sessions' gates using 30 to 45 percent of the machine |
| the same | 31.5 min | idle machine; the sum of two idle measurements: 24.0 min as below, and 7.5 min more for `gpu_rendering` as it was |
| `cargo test --workspace`, the graphics tests opening the adapters once | 24.0 min | idle machine (others 4 percent); 4.6 of 12 threads busy on average over the whole run |
| `python tools/test_gate.py` | **11.0 min** (658 s) | idle machine; 4,552 passed, 0 failed; the first run, with the graphics lane at normal priority, took 16.2 min |

The script builds once (`cargo test --workspace --no-run`) and runs the 247 test programs from a pool, longest first (the times of the last
run are in `target/test-gate-times.json`; with no file, as on a fresh checkout, the ten longest programs of 2026-12-06 start first, and such a run took 10.6 min). The programs that open a graphics device (`GPU_PROGRAMS` in the script: `gpu_rendering` and seven
of Cave's and 2048's) run one at a time in a lane of their own beside the pool, at above normal priority on Windows: the GPU tests take turns
because devices used at once have hung this machine twice (`GPU_TURN`). A program that opens a device and is not in the list is found in its
source, run in the lane, and reported, so the list cannot go stale quietly. Arguments after `--` go to cargo (`-- --exclude renderer`).
Do not read a time from it as a test's own: the tests of a program run beside the others of the pool.

**While Vintage Story (or its dedicated server) is running, the gate leaves it one of the six cores** (`tools/spare_core.py`, asked for by the
owner 2026-12-10): the build, the tests and what they start may use 10 of the 12 logical processors. The gate looks every ten seconds, so the
game may be started or closed in the middle of a run; seen to take effect within half a minute with the machine fully busy. It is only the gate:
a plain `cargo` command uses every core. What it costs in time was not measured. Its own tests are `python tools/spare_core_test.py`.

## Where the time was

Measured with a runner that timed every test program (wall time, CPU time of the program and what it started, peak memory) and every test.

- **The programs other than `gpu_rendering`: 21.3 min under load and 16.0 min idle, 6,100 to 6,200 CPU-seconds, 5 to 6.3 of 12 threads busy on
  average while they ran.** cargo runs one program at a time and a program takes as long as its slowest test: 157 of the 248 programs take under a
  second (28 s together), and `docking` takes 26 to 37 s for one test while its other 21 are done within 3.3 s. From a pool the same work takes
  about 10 minutes: 6,065 CPU-seconds on 12 threads is 8.4 minutes at the very best, and a simulation on the measured times put a pool of 3 to 6
  programs within 5 percent of that (a pool of 4 is the default).
- **The graphics tests, `gpu_rendering`: 15.1 min idle (908 s, 824 CPU-seconds), 21.1 min on a machine another session was using.** Its 208 tests take
  turns, and each opened a device on every one of the four adapters (about 1.1 s with the instance and the adapter list) and then built a renderer on
  each (`VoxelRenderer::new`: 90 ms on the card's Vulkan, 390 ms on the integrated GPU's DX12, 0.8 s for the four) to draw a 64 by 64 picture that takes
  under 12 ms. The adapters are now opened once for the test program (`ADAPTERS`): **7.7 min idle (461 s, 436 CPU-seconds)**, the same 221 tests
  passing. In the gate this program is the last to finish: beside the pool it took 895 s at normal priority and 588 s above it (461 s alone).
- **Two groups hold most of the CPU**: `world_view`'s `lod` (93 tests, **2,598 CPU-seconds, 43 percent of the total outside `gpu_rendering`**) and Cave's
  99 programs together (3,073), among them `golden_session`, `multiscale` and `play` (423, 451, 345).
- Outside the tests: doc tests are 12 s, cargo's own overhead between programs under a second each, and a full rebuild of every crate and test
  program 2.3 to 2.5 min idle (6 min 42 s at 8 jobs while other sessions were building). Cave's 99 test programs were 719 of the 1,452 unit-seconds that the
  247 test programs took to build, 7.3 s each (*believed* mostly linking).

## Found and not changed (the owner's choices)

- **`lod` is real work, not polling** (measured): its tests wait for worker threads in loops that sleep 300 microseconds, and with ten times
  longer sleeps one of the heaviest took the same CPU (23.8 and 23.7 CPU-seconds, 14.6 s wall both ways). Alone a test uses 1.2 to 2.1 cores for
  15 to 57 s; twelve at once took up to ten times as long each (179 s against 17 s alone), and the program's deadlines are 300 s, so do not crowd it.
- **Cave's 99 test programs as one** would save the linking (about 12 minutes of CPU on a full rebuild) and the 91 copies of `mod common`
  (2,709 lines) that each compiles. The pool already recovers the idle time, so the gain is the build. The graphics tests must stay apart or
  share one lock (`GPU_TURN`), and a scratch directory named by the process id and a short name would collide inside one process.
- **The renderer's pipelines** (*believed*): a part of the 436 CPU-seconds left in `gpu_rendering` is `VoxelRenderer::new` compiling the same
  shaders again for every test and adapter. Pipelines shared by the renderers of one device would be a change in `engine/renderer`.
- **Opt-level 3 for the workspace**, tried on six heavy tests alone: 467 to 399 CPU-seconds (**15 percent fewer**; from 4 percent more to 26 percent
  fewer), and the build of those targets took 61 s. Not worth the debugging cost alone. (The machine was shared, so the figures are noisy.)
- **A faster linker**: `rust-lld` is in the toolchain, but pointing cargo at its `lld-link.exe` made every build fail (exit 101, cause not looked
  into), and any change of linker rebuilds the build scripts and what depends on them. Not a finding either way.
- **`identity`**: `an_install_makes_its_identity_once_and_finds_it_again` took 12 s at no CPU in one run and 0.0 s three times alone: a stall of
  the machine (disk or scanning, *believed*) while other builds ran, not the test. The first run of a freshly linked `protocol` program stalled 8 s
  once (0.77 s when run again): *believed* the real-time scan of a new executable; leaving `target` out of it would help the builds as well. That is
  a setting of the machine, so it is not touched.
- Building a subset (`-p x`) unifies features differently and compiles some dependencies again (53 s for two small crates); a `--workspace`
  build keeps one set. A `--workspace --test x` build does the same when the test names fewer packages.
- **One failure in five gate runs**: a byte-exact picture comparison in `gpu_rendering` (`pack_settings.rs`, the cel pack's steps), of the same kind
  as two failures of 2026-11-19 on the integrated AMD adapter, so *believed* the known fault; it passed 30 of 30 alone with the adapters opened once and
  30 of 30 as it was. Whether opening them once makes it likelier cannot be told from 7 runs against 2 (`test-flakes.md` has the entry and what would settle it).
- Old notes said that nothing else can build while `cargo test` runs. In cargo 1.99 a second `cargo test --no-run` returned in 1.7 s while the
  first was running tests; while it builds, the lock is held as before (not tried again).

## The method

A cargo `runner` (`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER`) started every test program with libtest's JSON output and per-test times
(`-Z unstable-options --format json --report-time`, which a stable build accepts with `RUSTC_BOOTSTRAP=1` in the environment of the test program
only, so the build is not touched), in a Windows job object for the CPU time and peak memory of everything the program started, and wrote one
file per program. Heavy tests were run alone with `--exact --test-threads=1`. A machine shared with other sessions' gates makes wall times
unreliable (the runner recorded the share of the machine used by others: 30 to 99 percent in the slow runs), so CPU seconds were what was compared
across runs, and the figures marked idle were taken with nothing else running. libtest's event `timeout` is its warning after 60 s and not a
failure: 11 tests wait for the graphics turn while one draws, so most of `gpu_rendering` raises it, and a test's time in that program
includes the wait for the turn.
