// Changed for FerrisTube. See PATCHES.md.
//! One pass of the main-thread queue, bounded so the Android looper keeps
//! running its own work (frames, input, lifecycle) between passes.

/// Runs at most `budget` items from `next`. Items queued while the pass runs,
/// including ones a running item queues for itself, wait for a later pass.
/// Returns how many items ran.
pub(crate) fn run_pass<T>(budget: usize, mut next: impl FnMut() -> Option<T>, mut run: impl FnMut(T)) -> usize {
    let mut ran = 0;
    while ran < budget {
        let Some(item) = next() else { break };
        run(item);
        ran += 1;
    }
    ran
}

/// Whether a pass must wake the looper again itself: tasks remain but no wake byte
/// is waiting for them, because a full pipe dropped one. Tasks queued during the pass
/// wrote their own bytes; adding another would grow the next pass's budget by one
/// each time, until a task that requeues itself starves the looper after all.
pub(crate) fn needs_wake(tasks_remain: bool, bytes_waiting: usize) -> bool {
    tasks_remain && bytes_waiting == 0
}
