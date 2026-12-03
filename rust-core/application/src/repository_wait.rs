//! How long workflows wait for a repository read or reload.
//!
//! One limit for every wait on the repository worker: a cold status scan of a
//! very large worktree takes far longer than a small one, and a wait that gives
//! up early aborts or misreports work the user already confirmed.

use devmil_git::{Repository, RepositorySnapshot};
use std::sync::Arc;
use std::time::Duration;

/// The longest wait for a repository read, reload or reconciliation.
pub const REPOSITORY_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Refreshes `repository` and waits for the snapshot that refresh publishes;
/// None when the refresh failed or did not finish within the limit.
pub(crate) fn reload_and_wait(repository: &Repository) -> Option<Arc<RepositorySnapshot>> {
    repository.reload().ok().and_then(|ticket| {
        ticket
            .recv_timeout(REPOSITORY_READ_TIMEOUT)
            .and_then(Result::ok)
    })
}
