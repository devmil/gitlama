//! The detail inspector: what it shows and the slots that navigate it. The
//! diff rows are a `DiffModel`.

use crate::plumbing::Commands;
use gitlama_contract::diff::NativeDiffLayout;
use gitlama_contract::dto::NativeFileChangeKind;
use gitlama_workbench::inspector::{
    DiffOptions, InspectorService, Lens, Location, Phase, Scope, Target, change_path,
};
use gitlama_workbench::rt;
use qtbridge::qobject;
use serde_json::{Value, json};
use std::rc::Rc;

pub fn change_kind_name(kind: NativeFileChangeKind) -> &'static str {
    match kind {
        NativeFileChangeKind::Modified => "modified",
        NativeFileChangeKind::Added => "added",
        NativeFileChangeKind::Deleted => "deleted",
        NativeFileChangeKind::Renamed => "renamed",
        NativeFileChangeKind::Copied => "copied",
        NativeFileChangeKind::ModeChanged => "modeChanged",
        NativeFileChangeKind::TypeChanged => "typeChanged",
        NativeFileChangeKind::Binary => "binary",
        NativeFileChangeKind::Image => "image",
        NativeFileChangeKind::Submodule => "submodule",
        NativeFileChangeKind::Conflict => "conflict",
        NativeFileChangeKind::Untracked => "untracked",
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A path as text QML hands back unchanged (`path_text`).
use gitlama_workbench::path_text::{path_bytes, path_text};

use gitlama_workbench::inspector::whitespace_name;
pub use gitlama_workbench::inspector::whitespace_of as parse_whitespace;

/// The roles of the changed files list (`InspectorState::fileRows`).
/// (`filePath`, `rowDepth`, `isDirectory` and `isExpanded` leave `FileRow`'s own
/// properties alone.)
pub const FILE_ROW_ROLES: &[&str] = &[
    "key",
    "filePath",
    "label",
    "rowDepth",
    "isDirectory",
    "isExpanded",
    "kind",
    "mode",
    "oldPath",
];
/// The roles of the All files tree (`InspectorState::allRows`).
pub const ALL_ROW_ROLES: &[&str] = &[
    "key",
    "rowKind",
    "filePath",
    "label",
    "rowDepth",
    "isExpanded",
    "loading",
    "kind",
    "treeKind",
    "mode",
    "oldPath",
];

/// The inspector's rows, published to keyed models so a state change that
/// leaves them alone keeps every delegate.
pub struct Rows {
    pub files: Vec<Value>,
    pub all: Vec<Value>,
}

/// The changed files as list or tree rows (`FILE_ROW_ROLES`).
fn file_rows(
    files: &[gitlama_contract::dto::NativeCommitFile],
    tree: bool,
    collapsed: &std::collections::HashSet<String>,
) -> Vec<Value> {
    let rows = gitlama_workbench::path_tree::flatten(
        files.iter(),
        |file| path_text(change_path(file)),
        collapsed,
        tree,
        None,
    );
    rows.into_iter()
        .map(|row| match row.item {
            Some(file) => json!({
                "key": format!("file:{}", row.identity),
                "filePath": row.identity,
                "label": row.label,
                "rowDepth": row.depth,
                "isDirectory": false,
                "isExpanded": false,
                "kind": change_kind_name(file.kind),
                "mode": file.new_mode,
                "oldPath": path_text(&file.old_path),
            }),
            None => json!({
                "key": format!("dir:{}", row.identity),
                "filePath": row.identity,
                "label": row.label,
                "rowDepth": row.depth,
                "isDirectory": true,
                "isExpanded": !collapsed.contains(&row.identity),
                "kind": "",
                "mode": null,
                "oldPath": "",
            }),
        })
        .collect()
}

fn tree_kind_name(kind: gitlama_contract::dto::NativeTreeEntryKind) -> &'static str {
    use gitlama_contract::dto::NativeTreeEntryKind::*;
    match kind {
        Directory => "directory",
        File => "file",
        Symlink => "symlink",
        Submodule => "submodule",
    }
}

/// The All files tree's visible rows: folders and files of every open
/// folder, then a retry or "load more" row where a folder needs one.
fn all_rows(state: &gitlama_workbench::inspector::InspectorState) -> Vec<Value> {
    use gitlama_workbench::inspector::tree_key;
    let changed: std::collections::HashMap<String, &gitlama_contract::dto::NativeCommitFile> =
        state
            .inspection
            .as_ref()
            .map(|inspection| {
                inspection
                    .files
                    .iter()
                    .map(|file| (path_text(change_path(file)), file))
                    .collect()
            })
            .unwrap_or_default();
    let mut rows = Vec::new();
    fn add(
        state: &gitlama_workbench::inspector::InspectorState,
        changed: &std::collections::HashMap<String, &gitlama_contract::dto::NativeCommitFile>,
        directory: Option<&[u8]>,
        depth: usize,
        rows: &mut Vec<Value>,
    ) {
        let key = tree_key(directory);
        let Some(folder) = state.tree.get(&key) else {
            return;
        };
        for entry in &folder.entries {
            let path = path_text(&entry.path);
            let name = path.rsplit('/').next().unwrap_or_default().to_owned();
            if entry.kind == gitlama_contract::dto::NativeTreeEntryKind::Directory {
                let expanded = state.expanded.contains(&path);
                let loading =
                    expanded && state.tree.get(&path).is_some_and(|loaded| loaded.loading);
                rows.push(json!({"key": format!("dir:{path}"), "rowKind": "folder", "filePath": path, "label": name, "rowDepth": depth,
                    "isExpanded": expanded, "loading": loading, "kind": "", "treeKind": "directory", "mode": entry.mode, "oldPath": ""}));
                if expanded {
                    add(state, changed, Some(&entry.path), depth + 1, rows);
                }
                continue;
            }
            let change = changed.get(&path);
            rows.push(json!({"key": format!("file:{path}"), "rowKind": "file", "filePath": path, "label": name, "rowDepth": depth,
                "isExpanded": false, "loading": false,
                "kind": change.map_or("", |file| change_kind_name(file.kind)),
                "oldPath": change.map_or(String::new(), |file| path_text(&file.old_path)),
                "treeKind": tree_kind_name(entry.kind),
                "mode": change.map_or(entry.mode, |file| file.new_mode)}));
        }
        if folder.failed {
            rows.push(json!({"key": format!("retry:{key}"), "rowKind": "retry", "filePath": key, "label": "", "rowDepth": depth, "isExpanded": false,
                "loading": false, "kind": "", "treeKind": "", "mode": null, "oldPath": ""}));
        } else if folder.next_offset.is_some() {
            rows.push(json!({"key": format!("more:{key}"), "rowKind": "more", "filePath": key, "label": "", "rowDepth": depth, "isExpanded": false,
                "loading": folder.loading, "kind": "", "treeKind": "", "mode": null, "oldPath": ""}));
        }
    }
    add(state, &changed, None, 0, &mut rows);
    rows
}

pub fn project(
    inspector: &InspectorService,
    tree: bool,
    collapsed: &std::collections::HashSet<String>,
) -> (Value, Rows) {
    let state = inspector.current();
    let location = state.location.as_ref().map(|location| {
        json!({
            "kind": match location.target { Target::Commit(_) => "commit", Target::Comparison { .. } => "comparison" },
            "commit": location.target.commit(),
            "base": location.target.base(),
            "scope": match location.scope { Scope::Changed => "changed", Scope::All => "all" },
            "path": location.path.as_deref().map(path_text),
            "directory": location.directory,
            "lens": location.lens.name(),
            "lines": location.lines.map(|(first, last)| json!([first, last])),
            "historyCommit": location.history_commit,
            "anchor": location.anchor,
        })
    });
    // The contents lens: the file's lines, or why it shows none.
    let contents = state.file_bytes.as_ref().map(|bytes| {
        if bytes.is_empty() {
            return json!({"empty": true});
        }
        match std::str::from_utf8(bytes) {
            Ok(text) if !bytes.contains(&0) => {
                let mut lines: Vec<&str> = text.split('\n').collect();
                if lines.last() == Some(&"") {
                    lines.pop();
                }
                json!({"size": bytes.len(), "lines": lines.iter().map(|line| line.trim_end_matches('\r').replace('\t', "    ")).collect::<Vec<_>>()})
            }
            _ => {
                // Shown as text on request, NUL bytes as visible symbols.
                let text = String::from_utf8_lossy(bytes).replace('\0', "\u{2400}");
                let mut lines: Vec<&str> = text.split('\n').collect();
                if lines.last() == Some(&"") {
                    lines.pop();
                }
                json!({"binary": true, "size": bytes.len(), "lines": lines.iter().map(|line| line.replace('\t', "    ")).collect::<Vec<_>>()})
            }
        }
    });
    let history = state.history.as_ref().map(|history| {
        json!({
            "range": history.range,
            "incomplete": history.incomplete,
            "hasMore": history.next_offset.is_some(),
            "loadingMore": state.history_loading_more,
            "moreFailed": state.history_more_failed,
            "entries": history.entries.iter().map(|entry| json!({
                "commit": entry.commit,
                "author": text(&entry.author),
                "authorTime": entry.author_time,
                "summary": text(&entry.summary),
                "path": entry.path.as_deref().map(path_text),
                "oldPath": entry.old_path.as_deref().map(path_text),
            })).collect::<Vec<_>>(),
        })
    });
    let summary = state.inspection.as_ref().map(|inspection| {
        let detail = &inspection.detail;
        let message = text(&detail.message);
        let message = message.trim();
        let (subject, body) = match message.split_once('\n') {
            Some((subject, body)) => (subject.to_owned(), body.trim().to_owned()),
            None => (message.to_owned(), String::new()),
        };
        json!({
            "commit": detail.commit,
            "parents": detail.parents,
            "author": text(&detail.author),
            "avatarHash": detail.avatar_hash,
            "authorTime": detail.author_time,
            "committer": text(&detail.committer),
            "committerTime": detail.committer_time,
            "subject": subject,
            "body": body,
            "message": message,
        })
    });
    let files: Vec<Value> = state
        .inspection
        .as_ref()
        .map(|inspection| {
            inspection
                .files
                .iter()
                .map(|file| {
                    json!({
                        "path": path_text(change_path(file)),
                        "oldPath": path_text(&file.old_path),
                        "newPath": path_text(&file.new_path),
                        "kind": change_kind_name(file.kind),
                        "mode": file.new_mode,
                        "similarity": file.similarity,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let options = inspector.diff_options();
    let rows = Rows {
        files: state
            .inspection
            .as_ref()
            .map_or_else(Vec::new, |inspection| {
                file_rows(&inspection.files, tree, collapsed)
            }),
        all: if state
            .location
            .as_ref()
            .is_some_and(|location| location.scope == Scope::All)
        {
            all_rows(&state)
        } else {
            Vec::new()
        },
    };
    let value = json!({
        "phase": match state.phase { Phase::Empty => "empty", Phase::Loading => "loading", Phase::Ready => "ready", Phase::Failed => "failed" },
        "failure": state.failure.map(|code| code.name()),
        "contentFailure": state.content_failure.map(|code| code.name()),
        "contentLoading": state.content_loading,
        "location": location,
        "summary": summary,
        "files": files,
        "filesTree": tree,
        "allLoading": state.tree.get("").is_none_or(|root| root.loading),
        "hasDiff": state.diff.is_some(),
        "contents": contents,
        "hasBlame": state.blame.is_some(),
        "history": history,
        "historyEntry": state.history_entry.as_ref().map(|inspection| {
            let message = text(&inspection.detail.message);
            // A folder's history lists the commit's changes inside it.
            let folder = state
                .location
                .as_ref()
                .filter(|location| location.directory)
                .and_then(|location| location.path.clone())
                .map(|path| format!("{}/", path_text(&path).trim_end_matches('/')));
            json!({
                "commit": inspection.detail.commit,
                "subject": message.trim().lines().next().unwrap_or_default(),
                "author": text(&inspection.detail.author),
                "authorTime": inspection.detail.author_time,
                "files": inspection.files.len(),
                "folderFiles": folder.map(|prefix| inspection.files.iter().filter_map(|file| {
                    let path = path_text(if file.new_path.is_empty() { &file.old_path } else { &file.new_path });
                    path.starts_with(&prefix).then(|| json!({"path": path, "kind": change_kind_name(file.kind)}))
                }).collect::<Vec<_>>()),
            })
        }),
        "diffRows": state.diff.as_ref().map_or(0, |diff| diff.total()),
        // +/− of the whole change once all its rows have loaded.
        "diffCounts": state
            .diff
            .as_ref()
            .filter(|_| state.location.as_ref().is_some_and(|location| location.path.is_none()))
            .and_then(|diff| diff.complete_counts())
            .map(|(added, deleted)| json!({"added": added, "deleted": deleted})),
        "lensAvailability": state.lens_availability.iter().map(|(lens, reason)| json!({"lens": lens.name(), "reason": reason.map(|reason| reason.name())})).collect::<Vec<_>>(),
        "canBack": state.can_back,
        "canForward": state.can_forward,
        "allChangesTooLarge": state.all_changes_too_large,
        "options": {
            "contextLines": options.context_lines,
            "whitespace": whitespace_name(options.whitespace),
            "layout": match options.layout { NativeDiffLayout::Unified => "unified", NativeDiffLayout::SideBySide => "sideBySide" },
        },
        "forceText": inspector.force_text(),
    });
    (value, rows)
}

#[qobject(ConvertToCamelCase)]
mod inspector_state {
    use super::*;

    #[derive(Default)]
    pub struct InspectorState {
        pub commands: Option<Commands>,
        pub(crate) state: Value,
        /// The collapsed folders of the changed files tree, and the commit
        /// they belong to.
        pub(crate) collapsed: Rc<std::cell::RefCell<(String, std::collections::HashSet<String>)>>,
        /// The file menus' host actions, set once the services run.
        pub(crate) actions: Option<Rc<gitlama_workbench::inspector_actions::InspectorActions>>,
        /// An inspection window's own inspector; the History inspector when
        /// absent.
        pub(crate) service: Option<Rc<InspectorService>>,
        /// An inspection window's own object, for its signals.
        pub(crate) this: Option<std::rc::Weak<std::cell::RefCell<InspectorState>>>,
        /// The changed files and the All files tree (see `attach_row_models`).
        pub(crate) file_rows: Option<Rc<std::cell::RefCell<crate::row_model::RowModel>>>,
        pub(crate) all_rows: Option<Rc<std::cell::RefCell<crate::row_model::RowModel>>>,
    }

    impl InspectorState {
        qproperty!("state", Member = state, Notify = state_changed);

        #[qsignal]
        pub fn state_changed(&mut self);
        /// The answer of `search_diff`.
        #[qsignal]
        pub fn diff_searched(&mut self, query: String, case_sensitive: bool, matches: Value);
        /// The answer of `load_image_diff` for `key`.
        #[qsignal]
        pub fn image_diff_loaded(&mut self, key: String, image: Value);
        /// The answer of `load_hunks`.
        #[qsignal]
        pub fn hunks_loaded(&mut self, rows: Value);
        /// The answer of `copy_patch`: the patch text, empty when the
        /// selected rows hold no change or the diff was replaced.
        #[qsignal]
        pub fn patch_ready(&mut self, patch: String);

        /// The changed files, as list or tree rows.
        #[qslot]
        fn file_rows(&self) -> Rc<std::cell::RefCell<crate::row_model::RowModel>> {
            self.file_rows.clone().unwrap_or_default()
        }

        /// The All files tree's visible rows.
        #[qslot]
        fn all_rows(&self) -> Rc<std::cell::RefCell<crate::row_model::RowModel>> {
            self.all_rows.clone().unwrap_or_default()
        }

        #[qslot]
        fn back(&self) {
            self.with_inspector(|inspector| async move { inspector.jump(-1).await });
        }

        #[qslot]
        fn forward(&self) {
            self.with_inspector(|inspector| async move { inspector.jump(1).await });
        }

        #[qslot]
        fn up(&self) {
            self.with_inspector(|inspector| async move {
                inspector.up().await;
            });
        }

        #[qslot]
        fn retry(&self) {
            self.with_inspector(|inspector| async move { inspector.retry().await });
        }

        /// Shows file `path` of the target (an empty path shows every change).
        #[qslot]
        fn select_file(&self, path: String) {
            self.with_inspector(move |inspector| async move {
                let Some(location) = inspector.current().location else {
                    return;
                };
                let path = (!path.is_empty()).then(|| path_bytes(&path));
                inspector
                    .navigate(
                        Location {
                            path,
                            directory: false,
                            anchor: 0,
                            ..location
                        },
                        true,
                        false,
                        None,
                    )
                    .await;
            });
        }

        /// Shows lens `lens` (diff, contents, blame, history) of the file.
        #[qslot]
        fn select_lens(&self, lens: String) {
            self.with_inspector(move |inspector| async move {
                let Some(location) = inspector.current().location else {
                    return;
                };
                let lens = match lens.as_str() {
                    "contents" => Lens::Contents,
                    "blame" => Lens::Blame,
                    "history" => Lens::History,
                    _ => Lens::Diff,
                };
                inspector
                    .navigate(
                        Location {
                            lens,
                            anchor: 0,
                            ..location
                        },
                        true,
                        false,
                        None,
                    )
                    .await;
            });
        }

        /// The rows of the shown diff that contain `query`: answered by
        /// `diff_searched` (matches null when the search failed).
        #[qslot]
        fn search_diff(&self, query: String, case_sensitive: bool) {
            let (target, this) = (self.service.clone(), self.this.clone());
            let Some(commands) = self.commands.clone() else {
                return;
            };
            commands.post(move |driver| {
                let Some(services) = driver.app.services() else {
                    return;
                };
                let Some(document) = target
                    .clone()
                    .unwrap_or_else(|| Rc::clone(&services.inspector))
                    .current()
                    .diff
                else {
                    return;
                };
                let shared = this
                    .as_ref()
                    .and_then(std::rc::Weak::upgrade)
                    .unwrap_or_else(|| Rc::clone(&driver.inspector));
                rt::spawn_detached(async move {
                    let matches = document.search(&query, case_sensitive).await;
                    let value = matches.map_or(Value::Null, Value::from);
                    shared
                        .borrow_mut()
                        .diff_searched(query, case_sensitive, value);
                });
            });
        }

        /// Decodes both sides of an image change of the shown diff: answered
        /// by `image_diff_loaded` with `key`. An added or deleted image has an
        /// empty path on the side it is missing from.
        #[qslot]
        fn load_image_diff(&self, key: String, old_path: String, new_path: String) {
            let (target, this) = (self.service.clone(), self.this.clone());
            let Some(commands) = self.commands.clone() else {
                return;
            };
            commands.post(move |driver| {
                let Some(services) = driver.app.services() else {
                    return;
                };
                let inspector = target
                    .clone()
                    .unwrap_or_else(|| Rc::clone(&services.inspector));
                let shared = this
                    .as_ref()
                    .and_then(std::rc::Weak::upgrade)
                    .unwrap_or_else(|| Rc::clone(&driver.inspector));
                rt::spawn_detached(async move {
                    let result = inspector
                        .image_diff(side_path(&old_path), side_path(&new_path))
                        .await;
                    let value =
                        rt::blocking(move || gitlama_workbench::images::image_diff_value(result))
                            .await;
                    shared.borrow_mut().image_diff_loaded(key, value);
                });
            });
        }

        /// The patch of these rows of the shown diff (Copy as patch),
        /// answered by `patch_ready`; Latin-1 text when `latin1`.
        #[qslot]
        fn copy_patch(&self, rows: Vec<String>, latin1: bool) {
            let (target, this) = (self.service.clone(), self.this.clone());
            let Some(commands) = self.commands.clone() else {
                return;
            };
            commands.post(move |driver| {
                let Some(services) = driver.app.services() else {
                    return;
                };
                let Some(document) = target
                    .clone()
                    .unwrap_or_else(|| Rc::clone(&services.inspector))
                    .current()
                    .diff
                else {
                    return;
                };
                let shared = this
                    .as_ref()
                    .and_then(std::rc::Weak::upgrade)
                    .unwrap_or_else(|| Rc::clone(&driver.inspector));
                let patch = document.selection_patch(rows);
                rt::spawn_detached(async move {
                    let text = patch.await.map_or_else(String::new, |bytes| {
                        if latin1 {
                            bytes.iter().map(|byte| char::from(*byte)).collect()
                        } else {
                            String::from_utf8_lossy(&bytes).into_owned()
                        }
                    });
                    shared.borrow_mut().patch_ready(text);
                });
            });
        }

        /// Every hunk header row of the shown diff: answered by `hunks_loaded`.
        #[qslot]
        fn load_hunks(&self) {
            let (target, this) = (self.service.clone(), self.this.clone());
            let Some(commands) = self.commands.clone() else {
                return;
            };
            commands.post(move |driver| {
                let Some(services) = driver.app.services() else {
                    return;
                };
                let Some(document) = target
                    .clone()
                    .unwrap_or_else(|| Rc::clone(&services.inspector))
                    .current()
                    .diff
                else {
                    return;
                };
                let shared = this
                    .as_ref()
                    .and_then(std::rc::Weak::upgrade)
                    .unwrap_or_else(|| Rc::clone(&driver.inspector));
                rt::spawn_detached(async move {
                    let rows = document.hunks().await;
                    shared.borrow_mut().hunks_loaded(Value::from(rows));
                });
            });
        }

        /// Folds or unfolds folder `identity` of the changed files tree.
        #[qslot]
        fn toggle_folder(&self, identity: String) {
            let collapsed = Rc::clone(&self.collapsed);
            let Some(commands) = &self.commands else {
                return;
            };
            commands.post(move |driver| {
                {
                    let mut folded = collapsed.borrow_mut();
                    if !folded.1.remove(&identity) {
                        folded.1.insert(identity);
                    }
                }
                driver.project_inspector();
            });
        }

        /// Opens folder `path` of the All files tree ("" is the root).
        #[qslot]
        fn expand_directory(&self, path: String) {
            self.with_inspector(move |inspector| async move {
                inspector
                    .expand_directory((!path.is_empty()).then(|| path_bytes(&path)))
                    .await
            });
        }

        /// Closes folder `path` of the All files tree.
        #[qslot]
        fn collapse_directory(&self, path: String) {
            self.with_inspector(move |inspector| async move {
                inspector.collapse_directory(&path_bytes(&path))
            });
        }

        /// Loads the next entries of folder `path` ("" is the root).
        #[qslot]
        fn load_more_directory(&self, path: String) {
            self.with_inspector(move |inspector| async move {
                inspector
                    .load_more_directory((!path.is_empty()).then(|| path_bytes(&path)))
                    .await
            });
        }

        /// What the file menus of this inspector can do:
        /// {canOpenWorkingCopy, remote, hasDiffTool}.
        #[qslot]
        fn file_host(&self) -> Value {
            let Some(actions) = &self.actions else {
                return json!({});
            };
            json!({
                "canOpenWorkingCopy": actions.can_open_working_copy(),
                "remote": actions.remote(),
                "hasDiffTool": actions.diff_tool().is_some(),
            })
        }

        /// Whether the repository-relative `path` exists in the working tree.
        #[qslot]
        fn exists_in_working_tree(&self, path: String) -> bool {
            self.actions
                .as_ref()
                .is_some_and(|actions| actions.exists_in_working_tree(&path))
        }

        /// Shows lens `lens` of `path` (a folder when `directory`) in
        /// `revision`, or in the shown target when it is that target's commit;
        /// the shown scope stays while the target does.
        #[qslot]
        fn open_file_lens(&self, path: String, lens: String, directory: bool, revision: String) {
            self.with_inspector(move |inspector| async move {
                let shown = inspector.current().location;
                let target = match &shown {
                    Some(location)
                        if revision.is_empty() || location.target.commit() == revision =>
                    {
                        location.target.clone()
                    }
                    _ if revision.is_empty() => return,
                    _ => Target::Commit(revision),
                };
                let scope = shown
                    .as_ref()
                    .filter(|location| location.target == target)
                    .map_or(Scope::Changed, |location| location.scope);
                let lens = if directory {
                    Lens::History
                } else {
                    match lens.as_str() {
                        "contents" => Lens::Contents,
                        "blame" => Lens::Blame,
                        "history" => Lens::History,
                        _ => Lens::Diff,
                    }
                };
                let location = Location {
                    scope,
                    path: Some(path_bytes(&path)),
                    directory,
                    lens,
                    ..Location::of(target)
                };
                inspector.navigate(location, true, false, None).await;
            });
        }

        /// Restores `path` to its content in `commit` after a preview.
        #[qslot]
        fn restore_file(&self, path: String, commit: String) {
            let Some(commands) = &self.commands else {
                return;
            };
            commands.post(move |driver| {
                let Some(services) = driver.app.services() else {
                    return;
                };
                let actions = Rc::clone(&services.inspector_actions);
                rt::spawn_detached(async move { actions.restore(path, commit).await });
            });
        }

        /// Opens a change in the configured diff tool.
        #[qslot]
        fn external_diff(
            &self,
            old_revision: String,
            new_revision: String,
            old_path: String,
            path: String,
            kind: String,
        ) {
            let Some(commands) = &self.commands else {
                return;
            };
            let change =
                gitlama_workbench::inspector_actions::change_sides(&kind, &old_path, &path);
            let old_revision = (!old_revision.is_empty()).then_some(old_revision);
            commands.post(move |driver| {
                let Some(services) = driver.app.services() else {
                    return;
                };
                let actions = Rc::clone(&services.inspector_actions);
                rt::spawn_detached(async move {
                    actions
                        .external_diff(old_revision, new_revision, change)
                        .await
                });
            });
        }

        /// Shows lens `lens` of the working-tree `path` (a folder when
        /// `directory`) at the current commit in the History inspector.
        #[qslot]
        fn inspect_working_file(&self, path: String, lens: String, directory: bool) {
            let target = self.service.clone();
            let Some(commands) = &self.commands else {
                return;
            };
            commands.post(move |driver| {
                let Some(services) = driver.app.services() else {
                    return;
                };
                let head = services
                    .workspace
                    .current()
                    .and_then(|session| session.snapshot.status.as_ref()?.head_object_id.clone());
                let Some(head) = head else {
                    services
                        .notices
                        .status("commandContextUnavailable", Value::Null);
                    return;
                };
                let navigator = Rc::clone(&services.navigator);
                let inspector = target
                    .clone()
                    .unwrap_or_else(|| Rc::clone(&services.inspector));
                rt::spawn_detached(async move {
                    navigator
                        .show_commit(head.clone(), None, false, false)
                        .await;
                    let lens = match lens.as_str() {
                        "blame" => Lens::Blame,
                        "contents" => Lens::Contents,
                        _ => Lens::History,
                    };
                    let location = Location {
                        path: Some(path_bytes(&path)),
                        directory,
                        lens,
                        ..Location::of(Target::Commit(head))
                    };
                    inspector.navigate(location, true, false, None).await;
                });
            });
        }

        /// Shows commit `commit` (a parent of the shown one).
        #[qslot]
        fn show_commit(&self, commit: String) {
            self.with_inspector(move |inspector| async move {
                inspector
                    .navigate(Location::of(Target::Commit(commit)), true, false, None)
                    .await;
            });
        }

        /// Lists every file of the shown commit, or only the changed ones.
        #[qslot]
        fn set_all_files(&self, all: bool) {
            self.with_inspector(move |inspector| async move {
                let Some(location) = inspector.current().location else {
                    return;
                };
                let scope = if all { Scope::All } else { Scope::Changed };
                inspector
                    .navigate(
                        Location {
                            scope,
                            anchor: 0,
                            ..location
                        },
                        true,
                        false,
                        None,
                    )
                    .await;
            });
        }

        /// Loads the diff again with these options.
        #[qslot]
        fn set_diff_options(&self, context_lines: i32, whitespace: String, layout: String) {
            let options = DiffOptions {
                context_lines: context_lines.clamp(0, 100) as u32,
                whitespace: parse_whitespace(&whitespace),
                layout: if layout == "sideBySide" {
                    NativeDiffLayout::SideBySide
                } else {
                    NativeDiffLayout::Unified
                },
            };
            // The stored preferences are the source; the driver reloads
            // every diff that shows other options.
            if let Some(commands) = &self.commands {
                commands.post(move |driver| {
                    if let Some(services) = driver.app.services() {
                        drop(
                            services
                                .settings
                                .update(|document| options.store(&mut document.appearance)),
                        );
                    }
                });
            }
        }

        /// Reloads the shown diff reading its binary file as text.
        #[qslot]
        fn show_as_text(&self) {
            self.with_inspector(|inspector| async move { inspector.show_as_text().await });
        }

        /// Shows three more unchanged lines around each hunk, for this diff
        /// only (the stored preference stays).
        #[qslot]
        fn show_more_context(&self) {
            self.with_inspector(|inspector| async move {
                let mut options = inspector.diff_options();
                options.context_lines = (options.context_lines + 3).min(10_000);
                inspector.update_diff_options(options).await;
            });
        }

        /// Loads the blame page holding line `index` (0-based).
        #[qslot]
        fn ensure_blame_row(&self, index: i32) {
            self.with_inspector(move |inspector| async move {
                inspector.ensure_blame_row(index.max(0) as u64).await
            });
        }

        /// Blames line `index`'s file in the parent of its commit.
        #[qslot]
        fn blame_before(&self, index: i32) {
            self.with_inspector(move |inspector| async move {
                inspector.blame_before(index.max(0) as u64).await
            });
        }

        /// The history of lines `first`…`last` (1-based).
        #[qslot]
        fn line_history(&self, first: i32, last: i32) {
            self.with_inspector(move |inspector| async move {
                inspector
                    .line_history(first.max(1) as u64, last.max(first).max(1) as u64)
                    .await
            });
        }

        #[qslot]
        fn select_history_entry(&self, commit: String) {
            self.with_inspector(move |inspector| async move {
                inspector.select_history_entry(commit).await
            });
        }

        #[qslot]
        fn load_more_history(&self) {
            self.with_inspector(|inspector| async move { inspector.load_more_history().await });
        }

        /// Records the first visible row for Back and Forward.
        #[qslot]
        fn report_anchor(&self, anchor: i32) {
            self.with_inspector(move |inspector| async move {
                inspector.report_anchor(anchor.max(0) as u64);
            });
        }

        fn with_inspector<F, Fut>(&self, action: F)
        where
            F: FnOnce(Rc<InspectorService>) -> Fut + 'static,
            Fut: std::future::Future<Output = ()> + 'static,
        {
            let target = self.service.clone();
            if let Some(commands) = &self.commands {
                commands.post(move |driver| {
                    if let Some(services) = driver.app.services() {
                        rt::spawn_detached(action(
                            target
                                .clone()
                                .unwrap_or_else(|| Rc::clone(&services.inspector)),
                        ));
                    }
                });
            }
        }
    }
}

pub use inspector_state::InspectorState;

/// Gives `state` its keyed row models; call once after `attach_qobject`.
pub fn attach_row_models(state: &Rc<std::cell::RefCell<InspectorState>>) {
    use crate::row_model::RowModel;
    use qtbridge::QObjectHolder;
    let files = Rc::new(std::cell::RefCell::new(RowModel::with_roles(
        "key",
        FILE_ROW_ROLES,
    )));
    RowModel::attach_qobject(&files);
    let all = Rc::new(std::cell::RefCell::new(RowModel::with_roles(
        "key",
        ALL_ROW_ROLES,
    )));
    RowModel::attach_qobject(&all);
    let mut shown = state.borrow_mut();
    shown.file_rows = Some(files);
    shown.all_rows = Some(all);
}

/// The path of one side of a change; an empty one means the file is missing there.
fn side_path(path: &str) -> Option<Vec<u8>> {
    (!path.is_empty()).then(|| path_bytes(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitlama_contract::dto::NativeCommitFile;

    fn file(path: &str) -> NativeCommitFile {
        NativeCommitFile {
            old_mode: 0o100644,
            new_mode: 0o100644,
            old_object_id: None,
            new_object_id: None,
            kind: NativeFileChangeKind::Modified,
            similarity: None,
            old_path: path.as_bytes().to_vec(),
            new_path: path.as_bytes().to_vec(),
        }
    }

    #[test]
    fn an_added_or_deleted_image_has_no_path_on_its_missing_side() {
        assert_eq!(side_path(""), None);
        assert_eq!(side_path("a.png"), Some(b"a.png".to_vec()));
    }

    /// QML delegates require every role: a row missing one (or carrying a key the
    /// model does not publish) fails to create its delegate.
    #[test]
    fn changed_file_rows_carry_exactly_the_published_roles() {
        let files = [file("src/main.rs"), file("README.md")];
        for tree in [false, true] {
            let rows = file_rows(&files, tree, &Default::default());
            assert!(!rows.is_empty());
            for row in rows {
                let mut keys: Vec<&str> = row
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect();
                keys.sort_unstable();
                let mut roles = FILE_ROW_ROLES.to_vec();
                roles.sort_unstable();
                assert_eq!(keys, roles, "tree {tree}");
            }
        }
    }
}
