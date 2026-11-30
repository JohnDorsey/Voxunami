//! Lets the threads a player waits for go ahead of the ones that only catch up.

/// Puts the calling thread above the others of the program in the system's scheduling, for the thread that draws the frames and the one that ticks the server: while a
/// new place loads, the threads that make terrain and meshes keep every processor busy, and a frame then waited for its turn, which showed as stutters (frames of 40 to
/// 80 ms, about half of them late for the first seconds). Those threads are not lowered: lowered, they could be left with nothing at all. Does nothing on systems other
/// than Windows.
pub fn in_the_foreground() {
    #[cfg(windows)]
    {
        use thread_priority::{ThreadPriority, WinAPIThreadPriority, set_current_thread_priority};

        // (A system that refuses leaves the thread as it was, and the game runs as it would have without this.)
        let _ = set_current_thread_priority(ThreadPriority::Os(
            WinAPIThreadPriority::AboveNormal.into(),
        ));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use thread_priority::{ThreadPriority, WinAPIThreadPriority, get_current_thread_priority};

    #[test]
    fn a_thread_put_in_the_foreground_runs_above_normal_and_the_threads_it_starts_do_not() {
        let priority = || get_current_thread_priority().expect("a thread can ask for its priority");
        let (before, after, started_by_it) = std::thread::spawn(move || {
            let before = priority();
            super::in_the_foreground();
            let after = priority();
            let started_by_it = std::thread::spawn(priority).join().unwrap();
            (before, after, started_by_it)
        })
        .join()
        .unwrap();
        // (The threads that make terrain are started by a thread in the foreground, and must not take its place with it.)
        let normal = ThreadPriority::Os(WinAPIThreadPriority::Normal.into());
        let above = ThreadPriority::Os(WinAPIThreadPriority::AboveNormal.into());
        assert_eq!((before, after, started_by_it), (normal, above, normal));
    }
}
