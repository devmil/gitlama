//! Per-tab navigation, history invalidation and selection restoration.

use super::{Inner, Navigation, Pane, Tab, WorkspaceService};
use crate::history::{BranchFilter, SelectionOrigin};
use crate::rt;
use crate::session::{SessionIdentity, SessionState};
use gitlama_contract::dto::{NativeRepositorySnapshot, NativeRepositoryStatus};
use std::rc::Rc;

impl WorkspaceService {
    pub fn update_navigation(&self, tab_id: u64, navigation: Navigation) {
        {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            if navigation.pane != inner.tabs[index].navigation.pane {
                inner.opening_panes.remove(&tab_id);
            }
            if navigation.pane == Pane::History
                && let Some(selected) = &navigation.selected_identity
            {
                inner.history_selections.insert(tab_id, selected.clone());
            }
            inner.tabs[index].navigation = navigation;
        }
        self.publish_workspace();
    }

    /// Reloads the history the active tab shows in place.
    pub fn reload_shown_history(self: &Rc<Self>) {
        let Some(tab) = self.active_tab() else { return };
        if tab.navigation.pane != Pane::History {
            return;
        }
        self.load_history_for_tab(tab.id, false, None);
    }

    /// Loads the history of `tab_id` and selects its remembered commit or HEAD.
    pub async fn show_history(self: &Rc<Self>, tab_id: u64) {
        if let Some(load) = self.prepare_history_load(tab_id, true, None) {
            load.await;
        }
    }

    /// Filters the history graph of `tab_id` and remembers the filter.
    pub async fn set_branch_filter(self: &Rc<Self>, tab_id: u64, filter: BranchFilter) {
        let apply = {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            if inner.tabs[index].navigation.branch_filter == filter {
                return;
            }
            inner.tabs[index].navigation.branch_filter = filter;
            let active = inner.active_tab_id == Some(tab_id) && inner.tabs[index].session.is_some();
            active.then(|| Self::shown_filter(&inner, &inner.tabs[index]))
        };
        self.publish_workspace();
        if let Some(shown) = apply {
            self.history.apply_branch_filter(shown).await;
        }
    }

    /// Shows `reference` in the graph of `tab_id` even when the filter leaves
    /// it out, until another reference or None replaces it.
    pub async fn reveal_reference(self: &Rc<Self>, tab_id: u64, reference: Option<String>) {
        let apply = {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            let before = Self::shown_filter(&inner, &inner.tabs[index]);
            match reference {
                None => {
                    inner.revealed_references.remove(&tab_id);
                }
                Some(reference) => {
                    inner.revealed_references.insert(tab_id, reference);
                }
            }
            let shown = Self::shown_filter(&inner, &inner.tabs[index]);
            (shown != before
                && inner.active_tab_id == Some(tab_id)
                && inner.tabs[index].session.is_some())
            .then_some(shown)
        };
        if let Some(shown) = apply {
            self.history.apply_branch_filter(shown).await;
        }
    }

    /// The tab's branch filter plus the reference revealed in it.
    pub fn shown_branch_filter(&self, tab_id: u64) -> BranchFilter {
        let inner = self.inner.borrow();
        Self::index(&inner, tab_id).map_or(BranchFilter::NONE, |index| {
            Self::shown_filter(&inner, &inner.tabs[index])
        })
    }

    fn shown_filter(inner: &Inner, tab: &Tab) -> BranchFilter {
        let filter = &tab.navigation.branch_filter;
        match inner.revealed_references.get(&tab.id) {
            Some(revealed)
                if !filter.is_empty()
                    && !filter.contains(revealed)
                    && filter.len() < crate::history::BRANCH_FILTER_REFERENCES =>
            {
                BranchFilter::new(
                    filter
                        .references()
                        .iter()
                        .cloned()
                        .chain(std::iter::once(revealed.clone())),
                )
            }
            _ => filter.clone(),
        }
    }

    /// `entering` is false for a reload of the history already shown;
    /// `reveal` names a commit the reloaded history selects and scrolls to.
    pub(super) fn load_history_for_tab(
        self: &Rc<Self>,
        tab_id: u64,
        entering: bool,
        reveal: Option<String>,
    ) {
        if let Some(load) = self.prepare_history_load(tab_id, entering, reveal) {
            rt::spawn_detached(load);
        }
    }

    /// Resolve the target and consume any pending HEAD reveal before scheduling.
    /// Both awaited and detached loads must see the same tab revision.
    fn prepare_history_load(
        self: &Rc<Self>,
        tab_id: u64,
        entering: bool,
        reveal: Option<String>,
    ) -> Option<impl Future<Output = ()> + 'static> {
        let tab = self.tab(tab_id)?;
        let session = tab.session.as_ref()?;
        let reveal = reveal.or(self.take_head_reveal(&tab));
        if entering && reveal.is_none() && self.history_is_current(&tab, session) {
            self.history.restore_detail();
            return None;
        }
        let this = Rc::clone(self);
        let identity = session.identity;
        let selected = tab.navigation.selected_identity;
        Some(async move {
            match reveal {
                Some(commit) => this.load_history_and_reveal(tab_id, identity, commit).await,
                None => {
                    this.load_history_and_restore_selection(tab_id, identity, selected, entering)
                        .await
                }
            }
        })
    }

    fn record_history_basis(&self, tab_id: u64) {
        let snapshot = self
            .tab(tab_id)
            .and_then(|tab| tab.session.map(|session| session.snapshot));
        self.inner.borrow_mut().history_basis = snapshot.map(|snapshot| (tab_id, snapshot));
    }

    /// Whether History still shows `tab`'s complete graph and nothing it depends on changed
    /// since it was loaded: switching back to History then reloads nothing, which on a large
    /// repository rebuilt the graph, the selection and the inspected commit every time.
    fn history_is_current(&self, tab: &Tab, session: &SessionState) -> bool {
        let state = self.history.current();
        if self.history.identity() != Some(session.identity)
            || state.phase != crate::history::LoadPhase::Complete
        {
            return false;
        }
        let Some(page) = state.page.as_ref() else {
            return false;
        };
        // A commit chosen elsewhere meanwhile (the sidebar) is selected by a load.
        if let Some(selected) = &tab.navigation.selected_identity
            && !page.selected_object_ids.contains(selected)
        {
            return false;
        }
        let inner = self.inner.borrow();
        inner
            .history_basis
            .as_ref()
            .is_some_and(|(basis_tab, basis)| {
                *basis_tab == tab.id && !history_projection_changed(basis, &session.snapshot)
            })
    }

    fn take_head_reveal(&self, tab: &Tab) -> Option<String> {
        let head = tab
            .session
            .as_ref()
            .and_then(|session| session.head_object_id())
            .map(str::to_owned);
        self.inner
            .borrow_mut()
            .heads
            .take_reveal(tab.id, head.as_deref())
    }

    fn tab_shows_history_of(&self, tab_id: u64, identity: SessionIdentity) -> Option<Tab> {
        let inner = self.inner.borrow();
        let index = Self::index(&inner, tab_id)?;
        if inner.active_tab_id != Some(tab_id) {
            return None;
        }
        let tab = &inner.tabs[index];
        let session = tab.session.as_ref()?;
        (session.identity.native_id == identity.native_id
            && session.identity.generation == identity.generation
            && tab.navigation.pane == Pane::History)
            .then(|| tab.clone())
    }

    async fn load_history_and_reveal(
        self: &Rc<Self>,
        tab_id: u64,
        identity: SessionIdentity,
        object_id: String,
    ) {
        self.record_history_basis(tab_id);
        self.history.load(identity, vec![object_id.clone()]).await;
        for attempt in 0..3 {
            let Some(tab) = self.tab_shows_history_of(tab_id, identity) else {
                return;
            };
            if attempt == 0 {
                let mut navigation = tab.navigation.clone();
                navigation.selected_identity = Some(object_id.clone());
                self.update_navigation(tab_id, navigation);
            } else if tab.navigation.selected_identity.as_ref() != Some(&object_id) {
                return;
            }
            self.history
                .select(
                    Some(object_id.clone()),
                    false,
                    true,
                    false,
                    0,
                    SelectionOrigin::Graph,
                )
                .await;
            if self
                .history
                .current()
                .page
                .is_some_and(|page| page.selected_object_ids.contains(&object_id))
            {
                return;
            }
        }
    }

    async fn load_history_and_restore_selection(
        self: &Rc<Self>,
        tab_id: u64,
        identity: SessionIdentity,
        selected: Option<String>,
        entering: bool,
    ) {
        self.record_history_basis(tab_id);
        let remembered = selected.clone().or_else(|| {
            entering
                .then(|| self.inner.borrow().history_selections.get(&tab_id).cloned())
                .flatten()
        });
        self.history
            .load(identity, remembered.iter().cloned().collect())
            .await;
        if self
            .history
            .current()
            .page
            .is_some_and(|page| !page.selected_object_ids.is_empty())
        {
            return;
        }
        let mut expected = selected;
        for use_head in [false, true] {
            let Some(tab) = self.tab_shows_history_of(tab_id, identity) else {
                return;
            };
            if tab.navigation.selected_identity != expected {
                return;
            }
            let session = tab.session.as_ref().expect("session");
            let candidate = if use_head {
                session.head_object_id().map(str::to_owned).or_else(|| {
                    session
                        .snapshot
                        .identity
                        .as_ref()
                        .and_then(|identity| identity.head_object_id.clone())
                })
            } else {
                remembered.clone()
            };
            let Some(candidate) = candidate else { continue };
            if use_head && (!entering || Some(&candidate) == remembered.as_ref()) {
                continue;
            }
            if expected.as_ref() != Some(&candidate) {
                expected = Some(candidate.clone());
                let mut navigation = tab.navigation.clone();
                navigation.selected_identity = Some(candidate.clone());
                self.update_navigation(tab_id, navigation);
            }
            self.history
                .select(
                    Some(candidate.clone()),
                    false,
                    false,
                    true,
                    0,
                    SelectionOrigin::Graph,
                )
                .await;
            if self
                .history
                .current()
                .page
                .is_some_and(|page| page.selected_object_ids.contains(&candidate))
            {
                return;
            }
        }
    }
}

fn staged_entry_count(status: Option<&NativeRepositoryStatus>) -> usize {
    status.map_or(0, |status| {
        status
            .entries
            .iter()
            .filter(|entry| entry.index != gitlama_contract::dto::NativeChangeKind::Unmodified)
            .count()
    })
}

/// Whether what History shows (HEAD, WIP state, file counts, references)
/// changed between two snapshots.
pub(super) fn history_projection_changed(
    previous: &NativeRepositorySnapshot,
    next: &NativeRepositorySnapshot,
) -> bool {
    let old = previous.status.as_ref();
    let new = next.status.as_ref();
    if old.and_then(|s| s.head_object_id.as_ref()) != new.and_then(|s| s.head_object_id.as_ref())
        || old.map(|s| s.working_tree) != new.map(|s| s.working_tree)
        || old.map(|s| s.entries.len()) != new.map(|s| s.entries.len())
        || staged_entry_count(old) != staged_entry_count(new)
        || old.and_then(|s| s.branch_name.as_ref()) != new.and_then(|s| s.branch_name.as_ref())
    {
        return true;
    }
    let (old, new) = (&previous.refs, &next.refs);
    let branches = old.branches.len() == new.branches.len()
        && old.branches.iter().zip(&new.branches).all(|(left, right)| {
            left.name == right.name && left.target == right.target && left.head == right.head
        });
    let remotes = old.remotes.len() == new.remotes.len()
        && old.remotes.iter().zip(&new.remotes).all(|(left, right)| {
            left.name == right.name
                && left.branches.len() == right.branches.len()
                && left
                    .branches
                    .iter()
                    .zip(&right.branches)
                    .all(|(a, b)| a.name == b.name && a.target == b.target)
        });
    let tags = old.tags.len() == new.tags.len()
        && old
            .tags
            .iter()
            .zip(&new.tags)
            .all(|(left, right)| left.name == right.name && left.target == right.target);
    let stashes = old.stashes.len() == new.stashes.len()
        && old.stashes.iter().zip(&new.stashes).all(|(left, right)| {
            left.selector == right.selector
                && left.object_id == right.object_id
                && left.subject == right.subject
        });
    !(branches && remotes && tags && stashes)
}
