//! Lets the threads a player waits for go ahead of the ones that only catch up.

/// Puts the calling thread above the others of the program in the system's scheduling, for the thread that draws the frames and the one that ticks the server: while a
/// new place loads, the threads that make terrain and meshes keep every processor busy, and a frame then waited for its turn, which showed as stutters (frames of 40 to
/// 80 ms, about half of them late for the first seconds). Those threads are not lowered: lowered, they could be left with nothing at all. Does nothing on systems other
/// than Windows.
#[allow(unsafe_code)]
pub fn in_the_foreground() {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
        }
        /// `THREAD_PRIORITY_ABOVE_NORMAL`.
        const ABOVE_NORMAL: i32 = 1;
        // SAFETY: both are functions of kernel32 with these signatures; the handle of the calling thread is always valid, and nothing but its scheduling changes.
        unsafe {
            SetThreadPriority(GetCurrentThread(), ABOVE_NORMAL);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[allow(unsafe_code)]
    fn priority_of_this_thread() -> i32 {
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn GetThreadPriority(thread: *mut std::ffi::c_void) -> i32;
        }
        // SAFETY: as above.
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    #[test]
    fn a_thread_put_in_the_foreground_runs_above_normal_and_the_threads_it_starts_do_not() {
        let (before, after, started_by_it) = std::thread::spawn(|| {
            let before = priority_of_this_thread();
            super::in_the_foreground();
            let after = priority_of_this_thread();
            let started_by_it = std::thread::spawn(priority_of_this_thread).join().unwrap();
            (before, after, started_by_it)
        })
        .join()
        .unwrap();
        // (The threads that make terrain are started by a thread in the foreground, and must not take its place with it.)
        assert_eq!((before, after, started_by_it), (0, 1, 0));
    }
}
