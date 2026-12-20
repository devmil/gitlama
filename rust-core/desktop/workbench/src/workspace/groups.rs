//! Tab ordering, group membership and visibility within one window.

use super::{Inner, Tab, TabGroup, WorkspaceService, strip::entry_of};
use crate::appearance::{PALETTE_COLORS, is_color_key, is_icon, normalize_tab_name};
use gitlama_contract::domain::path_identity::NativePathIdentity;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

fn worktree_ids(tabs: &[Tab], id: u64) -> HashSet<u64> {
    entry_of(tabs, id).iter().map(|tab| tab.id).collect()
}

impl WorkspaceService {
    pub fn reorder_tab(&self, tab_id: u64, target_index: usize) {
        {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            if inner.tabs.len() < 2 {
                return;
            }
            let bounded = target_index.min(inner.tabs.len() - 1);
            if index == bounded {
                return;
            }
            let tab = inner.tabs.remove(index);
            let previous = tab.group_id;
            inner.tabs.insert(bounded, tab);
            let before = if bounded > 0 {
                inner.tabs[bounded - 1].group_id
            } else {
                None
            };
            let after = if bounded + 1 < inner.tabs.len() {
                inner.tabs[bounded + 1].group_id
            } else {
                None
            };
            let group = if before.is_some() && before == after {
                before
            } else if previous.is_some() && (before == previous || after == previous) {
                previous
            } else {
                None
            };
            inner.tabs[bounded].group_id = group;
            Self::keep_worktrees_together(&mut inner, Some(tab_id));
            Self::keep_groups_together(&mut inner);
        }
        self.publish_workspace();
    }

    /// Puts `tab_id` at `target_index` in `group_id`, or in no group.
    pub fn move_tab(&self, tab_id: u64, target_index: usize, group_id: Option<u64>) {
        {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            let group = group_id.filter(|id| Self::group_index(&inner, *id).is_some());
            let mut tab = inner.tabs.remove(index);
            tab.group_id = group;
            let target = target_index.min(inner.tabs.len());
            inner.tabs.insert(target, tab);
            Self::keep_worktrees_together(&mut inner, Some(tab_id));
            Self::keep_groups_together(&mut inner);
        }
        self.publish_workspace();
    }

    /// Puts `tab_id` at `target_index` among the other open worktrees of its
    /// repository.
    pub fn move_worktree_tab(&self, tab_id: u64, target_index: i64) {
        {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            let others: Vec<_> = entry_of(&inner.tabs, tab_id)
                .iter()
                .filter(|tab| tab.id != tab_id)
                .map(|tab| tab.id)
                .collect();
            if others.is_empty() {
                return;
            }
            let tab = inner.tabs.remove(index);
            let target = if target_index < 0 {
                Self::index(&inner, others[0]).unwrap_or(0)
            } else if (target_index as usize) < others.len() {
                Self::index(&inner, others[target_index as usize]).unwrap_or(0)
            } else {
                Self::index(&inner, *others.last().expect("others")).map_or(0, |index| index + 1)
            };
            let target = target.min(inner.tabs.len());
            inner.tabs.insert(target, tab);
        }
        self.publish_workspace();
    }

    /// Moves every tab of `group_id` so the group starts at `target_index`.
    pub fn move_tab_group(&self, group_id: u64, target_index: usize) {
        {
            let mut inner = self.inner.borrow_mut();
            if Self::group_index(&inner, group_id).is_none() {
                return;
            }
            let members: Vec<Tab> = inner
                .tabs
                .iter()
                .filter(|tab| tab.group_id == Some(group_id))
                .cloned()
                .collect();
            if members.is_empty() {
                return;
            }
            inner.tabs.retain(|tab| tab.group_id != Some(group_id));
            let mut target = target_index.min(inner.tabs.len());
            if target > 0 && target < inner.tabs.len() {
                let split = inner.tabs[target - 1].group_id;
                if split.is_some() && split == inner.tabs[target].group_id {
                    target = inner
                        .tabs
                        .iter()
                        .rposition(|tab| tab.group_id == split)
                        .map_or(target, |index| index + 1);
                }
            }
            for (offset, member) in members.into_iter().enumerate() {
                inner.tabs.insert(target + offset, member);
            }
        }
        self.publish_workspace();
    }

    /// Gives `group_id` its name, colour and icon at once.
    pub fn edit_tab_group(&self, group_id: u64, name: &str, color: &str, icon: Option<&str>) {
        let name = normalize_tab_name(name).unwrap_or_default();
        let color = color.to_owned();
        let icon = icon.filter(|icon| is_icon(icon)).map(str::to_owned);
        self.update_group(group_id, |group| {
            group.name = name;
            if is_color_key(&color) {
                group.color = color;
            }
            group.icon = icon;
        });
    }

    /// Puts `tab_id` in a new group with the first colour no group has.
    pub fn create_tab_group(&self, tab_id: u64) -> Option<u64> {
        let group_id = {
            let mut inner = self.inner.borrow_mut();
            let index = Self::index(&inner, tab_id)?;
            let used: HashSet<&str> = inner
                .groups
                .iter()
                .map(|group| group.color.as_str())
                .collect();
            let color = PALETTE_COLORS
                .iter()
                .find(|color| !used.contains(**color))
                .copied()
                .unwrap_or(PALETTE_COLORS[inner.groups.len() % PALETTE_COLORS.len()])
                .to_owned();
            let group_id = Self::add_group_to(&mut inner, String::new(), Some(color), None, false);
            Self::move_into_group(&mut inner, index, group_id);
            Self::keep_worktrees_together(&mut inner, Some(tab_id));
            group_id
        };
        self.publish_workspace();
        Some(group_id)
    }

    pub fn add_tab_to_group(&self, tab_id: u64, group_id: u64) {
        {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            if Self::group_index(&inner, group_id).is_none()
                || inner.tabs[index].group_id == Some(group_id)
            {
                return;
            }
            Self::move_into_group(&mut inner, index, group_id);
            Self::keep_worktrees_together(&mut inner, Some(tab_id));
        }
        self.publish_workspace();
    }

    /// Takes `tab_id` out of its group; it stands right after the group.
    pub fn remove_tab_from_group(&self, tab_id: u64) {
        {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::index(&inner, tab_id) else {
                return;
            };
            let Some(group_id) = inner.tabs[index].group_id else {
                return;
            };
            let worktrees = worktree_ids(&inner.tabs, tab_id);
            let mut tab = inner.tabs.remove(index);
            tab.group_id = None;
            let last = inner
                .tabs
                .iter()
                .rposition(|item| item.group_id == Some(group_id) && !worktrees.contains(&item.id));
            let target = last.map_or(0, |last| last + 1);
            inner.tabs.insert(target, tab);
            Self::keep_worktrees_together(&mut inner, Some(tab_id));
        }
        self.publish_workspace();
    }

    pub fn rename_tab_group(&self, group_id: u64, name: &str) {
        let name = normalize_tab_name(name).unwrap_or_default();
        self.update_group(group_id, |group| group.name = name);
    }

    /// Collapses or expands `group_id`. Collapsing the active tab's group
    /// activates the nearest tab outside it; with none, it stays open.
    pub fn set_tab_group_collapsed(self: &Rc<Self>, group_id: u64, collapsed: bool) {
        let replacement = {
            let mut inner = self.inner.borrow_mut();
            let Some(group_index) = Self::group_index(&inner, group_id) else {
                return;
            };
            if inner.groups[group_index].collapsed == collapsed {
                return;
            }
            let active_index = inner.active_tab_id.and_then(|id| Self::index(&inner, id));
            if collapsed
                && let Some(active_index) = active_index
                && inner.tabs[active_index].group_id == Some(group_id)
            {
                let Some(replacement) =
                    Self::visible_neighbour(&inner, active_index, Some(group_id))
                else {
                    return;
                };
                inner.groups[group_index].collapsed = true;
                Some(replacement)
            } else {
                inner.groups[group_index].collapsed = collapsed;
                None
            }
        };
        match replacement {
            Some(tab_id) => self.activate_tab(tab_id),
            None => self.publish_workspace(),
        }
    }

    /// Dissolves `group_id`; its tabs stay open where they are.
    pub fn ungroup_tabs(&self, group_id: u64) {
        {
            let mut inner = self.inner.borrow_mut();
            if Self::group_index(&inner, group_id).is_none() {
                return;
            }
            for tab in &mut inner.tabs {
                if tab.group_id == Some(group_id) {
                    tab.group_id = None;
                }
            }
            inner.groups.retain(|group| group.id != group_id);
        }
        self.publish_workspace();
    }

    pub async fn close_tabs(self: &Rc<Self>, tab_ids: Vec<u64>) {
        for tab_id in tab_ids {
            if self.disposed() {
                return;
            }
            self.close_tab(tab_id).await;
        }
    }

    pub async fn close_tab_group(self: &Rc<Self>, group_id: u64) {
        let members: Vec<u64> = self
            .inner
            .borrow()
            .tabs
            .iter()
            .filter(|tab| tab.group_id == Some(group_id))
            .map(|tab| tab.id)
            .collect();
        self.close_tabs(members).await;
    }

    pub(super) fn add_group(
        &self,
        name: String,
        color: Option<String>,
        icon: Option<String>,
        collapsed: bool,
    ) -> u64 {
        Self::add_group_to(&mut self.inner.borrow_mut(), name, color, icon, collapsed)
    }

    fn add_group_to(
        inner: &mut Inner,
        name: String,
        color: Option<String>,
        icon: Option<String>,
        collapsed: bool,
    ) -> u64 {
        let id = inner.next_group_id;
        inner.next_group_id += 1;
        inner.groups.push(TabGroup {
            id,
            name,
            color: color.unwrap_or_else(|| PALETTE_COLORS[0].to_owned()),
            icon,
            collapsed,
        });
        id
    }

    fn group_index(inner: &Inner, group_id: u64) -> Option<usize> {
        inner.groups.iter().position(|group| group.id == group_id)
    }

    fn update_group(&self, group_id: u64, update: impl FnOnce(&mut TabGroup)) {
        {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = Self::group_index(&inner, group_id) else {
                return;
            };
            let mut next = inner.groups[index].clone();
            update(&mut next);
            if next == inner.groups[index] {
                return;
            }
            inner.groups[index] = next;
        }
        self.publish_workspace();
    }

    fn move_into_group(inner: &mut Inner, index: usize, group_id: u64) {
        let worktrees = worktree_ids(&inner.tabs, inner.tabs[index].id);
        let mut tab = inner.tabs.remove(index);
        let previous = tab.group_id;
        let last = inner
            .tabs
            .iter()
            .rposition(|item| item.group_id == Some(group_id) && !worktrees.contains(&item.id));
        let previous_last = previous.and_then(|previous| {
            inner
                .tabs
                .iter()
                .rposition(|item| item.group_id == Some(previous) && !worktrees.contains(&item.id))
        });
        let target = match (last, previous_last) {
            (Some(last), _) => last + 1,
            (None, Some(previous_last)) => previous_last + 1,
            (None, None) => index,
        };
        tab.group_id = Some(group_id);
        let target = target.min(inner.tabs.len());
        inner.tabs.insert(target, tab);
    }

    /// Gathers each group's tabs where its first tab stands, keeping order.
    fn keep_groups_together(inner: &mut Inner) {
        let mut placed = HashSet::new();
        let mut ordered = Vec::with_capacity(inner.tabs.len());
        for tab in &inner.tabs {
            match tab.group_id {
                None => ordered.push(tab.clone()),
                Some(group) => {
                    if placed.insert(group) {
                        ordered.extend(
                            inner
                                .tabs
                                .iter()
                                .filter(|item| item.group_id == Some(group))
                                .cloned(),
                        );
                    }
                }
            }
        }
        inner.tabs = ordered;
    }

    /// Gathers the open worktrees of each repository where its leader tab
    /// stands, or its first tab, in the leader's group.
    pub(super) fn keep_worktrees_together(inner: &mut Inner, leader: Option<u64>) {
        let mut worktrees: HashMap<NativePathIdentity, Vec<u64>> = HashMap::new();
        for tab in &inner.tabs {
            if let Some(repository) = tab.repository() {
                worktrees
                    .entry(repository.clone())
                    .or_default()
                    .push(tab.id);
            }
        }
        if !worktrees.values().any(|tabs| tabs.len() > 1) {
            return;
        }
        let by_id: HashMap<u64, Tab> = inner.tabs.iter().map(|tab| (tab.id, tab.clone())).collect();
        let mut ordered = Vec::with_capacity(inner.tabs.len());
        for tab in &inner.tabs {
            let members = tab
                .repository()
                .and_then(|repository| worktrees.get(repository));
            let Some(members) = members.filter(|members| members.len() >= 2) else {
                ordered.push(tab.clone());
                continue;
            };
            let anchor = if leader.is_some_and(|leader| members.contains(&leader)) {
                leader.expect("leader")
            } else {
                members[0]
            };
            if tab.id != anchor {
                continue;
            }
            let group = tab.group_id;
            for member in members {
                let mut member = by_id[member].clone();
                member.group_id = group;
                ordered.push(member);
            }
        }
        inner.tabs = ordered;
    }

    /// Drops groups without tabs and opens the active tab's group.
    pub(super) fn settle_groups(inner: &mut Inner) {
        let used: HashSet<Option<u64>> = inner.tabs.iter().map(|tab| tab.group_id).collect();
        inner.groups.retain(|group| used.contains(&Some(group.id)));
        if let Some(active) = inner.active_tab_id.and_then(|id| Self::index(inner, id)) {
            Self::expand_group_of(inner, active);
        }
    }

    pub(super) fn expand_group_of(inner: &mut Inner, tab_index: usize) {
        let Some(group_id) = inner.tabs[tab_index].group_id else {
            return;
        };
        if let Some(index) = Self::group_index(inner, group_id)
            && inner.groups[index].collapsed
        {
            inner.groups[index].collapsed = false;
        }
    }

    pub(super) fn hidden(inner: &Inner, tab: &Tab) -> bool {
        inner
            .groups
            .iter()
            .any(|group| Some(group.id) == tab.group_id && group.collapsed)
    }

    /// The closest shown tab to `index` outside `except`, looking right first.
    pub(super) fn visible_neighbour(
        inner: &Inner,
        index: usize,
        except: Option<u64>,
    ) -> Option<u64> {
        let count = inner.tabs.len() as i64;
        for distance in 1..count {
            for candidate in [index as i64 + distance, index as i64 - distance] {
                if candidate < 0 || candidate >= count {
                    continue;
                }
                let tab = &inner.tabs[candidate as usize];
                if tab.group_id.is_some() && tab.group_id == except {
                    continue;
                }
                if !Self::hidden(inner, tab) {
                    return Some(tab.id);
                }
            }
        }
        None
    }
}
