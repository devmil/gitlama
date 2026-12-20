//! Repository entries in the tab strip. Only tab IDs cross the view boundary.

use super::Tab;
use gitlama_contract::domain::path_identity::NativePathIdentity;
use std::collections::HashMap;

/// Workspace ordering keeps worktrees adjacent. Two unresolved tabs are
/// independent even though neither has a repository yet.
pub(super) fn entries(tabs: &[Tab]) -> impl Iterator<Item = &[Tab]> {
    tabs.chunk_by(|a, b| a.repository().is_some() && a.repository() == b.repository())
}

pub(super) fn entry_of(tabs: &[Tab], id: u64) -> &[Tab] {
    entries(tabs)
        .find(|entry| entry.iter().any(|tab| tab.id == id))
        .unwrap_or_default()
}

#[derive(Default)]
pub struct TabStrip {
    repositories: HashMap<NativePathIdentity, RepositoryEntry>,
}

struct RepositoryEntry {
    id: u64,
    last_active: Option<u64>,
}

impl TabStrip {
    /// Project each tab with its stable strip ID and the tab to activate.
    /// Forget a repository once it no longer has multiple open worktrees.
    pub fn project<T>(
        &mut self,
        tabs: &[Tab],
        active: Option<u64>,
        mut render: impl FnMut(&Tab, u64, u64) -> T,
    ) -> Vec<T> {
        let mut next = HashMap::new();
        let mut result = Vec::with_capacity(tabs.len());
        for entry in entries(tabs) {
            let first = &entry[0];
            if entry.len() == 1 {
                result.push(render(first, first.id, first.id));
                continue;
            }
            let repository = first.repository().expect("worktrees share a repository");
            let mut state = self
                .repositories
                .remove(repository)
                .unwrap_or(RepositoryEntry {
                    id: first.id,
                    last_active: None,
                });
            let contains = |id| entry.iter().any(|tab| tab.id == id);
            // A closed tab's ID can still identify its strip entry, unless
            // the tab is live elsewhere (for example during a reconnect).
            if !contains(state.id) && tabs.iter().any(|tab| tab.id == state.id) {
                state.id = first.id;
            }
            if active.is_some_and(contains) {
                state.last_active = active;
            }
            let representative = state
                .last_active
                .filter(|id| contains(*id))
                .or_else(|| {
                    entry
                        .iter()
                        .find(|tab| tab.is_main_worktree())
                        .map(|tab| tab.id)
                })
                .unwrap_or(first.id);
            result.extend(
                entry
                    .iter()
                    .map(|tab| render(tab, state.id, representative)),
            );
            next.insert(repository.clone(), state);
        }
        self.repositories = next;
        result
    }
}
