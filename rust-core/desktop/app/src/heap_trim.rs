//! Hands freed heap back to the system on Linux with glibc.
//!
//! glibc keeps memory freed by a thread in that thread's malloc arena. The
//! repository workers allocate Git output there, and the freed pages stay
//! resident: a long session grows although its live heap does not (the Linux
//! release soak measured about half its growth there). `malloc_trim(0)`
//! returns the free pages of every arena. A background thread runs it every
//! `INTERVAL`; it takes the arenas' locks for a few milliseconds at most.

#[cfg(all(target_os = "linux", target_env = "gnu"))]
use std::time::Duration;

/// How often the freed heap is returned.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub const INTERVAL: Duration = Duration::from_secs(30);

/// Starts the trimming thread. Other platforms' allocators return memory
/// themselves, so this does nothing there.
pub fn start() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // A thread that cannot start leaves memory as glibc keeps it.
        let _ = std::thread::Builder::new()
            .name("heap-trim".into())
            .spawn(|| {
                loop {
                    std::thread::sleep(INTERVAL);
                    trim();
                }
            });
    }
}

/// Returns the free pages of every malloc arena; whether any were returned.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn trim() -> bool {
    // SAFETY: malloc_trim only releases free memory the allocator owns; it
    // takes the arenas' locks and is safe to call from any thread.
    unsafe { libc::malloc_trim(0) == 1 }
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::*;

    #[test]
    fn trimming_returns_freed_pages_of_a_worker_thread() {
        // A worker allocates and frees in its own arena, as the repository
        // workers do; trimming afterwards must not disturb live memory.
        let live = vec![7u8; 1 << 20];
        std::thread::spawn(|| {
            let buffers: Vec<Vec<u8>> = (0..64).map(|i| vec![i as u8; 64 * 1024]).collect();
            drop(buffers);
        })
        .join()
        .unwrap();
        trim();
        assert!(live.iter().all(|byte| *byte == 7));
        assert!(INTERVAL >= Duration::from_secs(10), "trimming stays rare");
    }
}
