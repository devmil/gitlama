//! Saved navigation, open worktrees, tab groups and recent repositories.

use super::{Navigation, Pane, Route, WorkspaceService};
use crate::history::BranchFilter;
use gitlama_contract::domain::path_identity::NativePathIdentity;
use gitlama_contract::dto::{NativeRepositoryPhase, NativeRepositorySnapshot};
use gitlama_contract::storage::{NativeTabGroup, NativeWorktreeSettings};

impl WorkspaceService {
    pub(super) fn navigation_for(&self, identity: Option<&NativePathIdentity>) -> Navigation {
        let (Some(settings), Some(identity)) = (&self.settings, identity) else {
            return Navigation::default();
        };
        settings.with(|document| {
            let Some(saved) = document
                .worktrees
                .iter()
                .find(|worktree| &worktree.identity == identity)
            else {
                return Navigation::default();
            };
            Navigation {
                pane: Pane::parse(&saved.pane).unwrap_or(Pane::Changes),
                route: Route::parse(&saved.route).unwrap_or(Route::Repository),
                selected_identity: saved.anchor.clone(),
                changes_scroll_offset: saved.changes_scroll_offset as f64,
                history_scroll_offset: saved.history_scroll_offset as f64,
                branch_filter: BranchFilter::new(saved.branch_filter.iter().cloned()),
            }
        })
    }

    pub(super) fn persist(&self) {
        let Some(settings) = &self.settings else {
            return;
        };
        let inner = self.inner.borrow();
        let active_identity = inner
            .active_tab_id
            .and_then(|id| inner.tabs.iter().find(|tab| tab.id == id))
            .and_then(|tab| tab.canonical_identity().cloned());
        let mut identities: Vec<NativePathIdentity> = Vec::new();
        for tab in &inner.tabs {
            if let Some(identity) = tab.canonical_identity()
                && !identities.contains(identity)
            {
                identities.push(identity.clone());
            }
        }
        let (mut worktrees, current_groups, current_open, current_active) =
            settings.with(|document| {
                (
                    document.worktrees.clone(),
                    document.tab_groups.clone(),
                    document.open_worktrees.clone(),
                    document.active_worktree.clone(),
                )
            });
        let before = worktrees.clone();
        for tab in &inner.tabs {
            let Some(identity) = tab.canonical_identity() else {
                continue;
            };
            let navigation = &tab.navigation;
            let position = worktrees
                .iter()
                .position(|worktree| &worktree.identity == identity);
            let mut updated = match position {
                Some(position) => worktrees[position].clone(),
                None => NativeWorktreeSettings {
                    identity: identity.clone(),
                    filter: String::new(),
                    anchor: None,
                    pane: "changes".into(),
                    route: "repository".into(),
                    changes_scroll_offset: 0,
                    history_scroll_offset: 0,
                    draft: gitlama_contract::storage::NativeCommitDraft {
                        subject: String::new(),
                        description: String::new(),
                    },
                    branch_filter: Vec::new(),
                },
            };
            updated.anchor = navigation.selected_identity.clone();
            updated.pane = navigation.pane.name().into();
            updated.route = navigation.route.name().into();
            updated.changes_scroll_offset =
                navigation.changes_scroll_offset.round().max(0.0) as u64;
            updated.history_scroll_offset =
                navigation.history_scroll_offset.round().max(0.0) as u64;
            updated.branch_filter = navigation.branch_filter.references().to_vec();
            match position {
                Some(position) => worktrees[position] = updated,
                None => worktrees.push(updated),
            }
        }
        let mut tab_groups = Vec::new();
        for group in &inner.groups {
            let members: Vec<NativePathIdentity> = inner
                .tabs
                .iter()
                .filter(|tab| tab.group_id == Some(group.id))
                .filter_map(|tab| tab.canonical_identity().cloned())
                .collect();
            if members.is_empty() {
                continue;
            }
            tab_groups.push(NativeTabGroup {
                name: group.name.clone(),
                color: group.color.clone(),
                icon: group.icon.clone(),
                collapsed: group.collapsed,
                members,
            });
        }
        if worktrees == before
            && identities == current_open
            && tab_groups == current_groups
            && active_identity == current_active
        {
            return;
        }
        drop(inner);
        let _ = settings.update(|document| {
            document.worktrees = worktrees;
            document.open_worktrees = identities;
            document.tab_groups = tab_groups;
            document.active_worktree = active_identity;
        });
    }

    /// Puts a loaded repository first among the recent ones.
    pub(super) fn record_recent(&self, snapshot: &NativeRepositorySnapshot) {
        let Some(settings) = &self.settings else {
            return;
        };
        if snapshot.phase != NativeRepositoryPhase::Ready {
            return;
        }
        let Some(identity) = snapshot
            .identity
            .as_ref()
            .map(|identity| identity.worktree_root.clone())
        else {
            return;
        };
        if settings.with(|document| document.recent_repositories.first() == Some(&identity)) {
            return;
        }
        let _ = settings.update(|document| {
            let mut recents = vec![identity.clone()];
            recents.extend(
                document
                    .recent_repositories
                    .iter()
                    .filter(|recent| **recent != identity)
                    .cloned(),
            );
            recents.truncate(100);
            document.recent_repositories = recents;
        });
    }
}
