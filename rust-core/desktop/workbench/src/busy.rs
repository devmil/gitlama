//! Which repository tabs are busy with a workflow. Blocking operations hold the tab's other
//! commands; non-blocking ones (staging) only mark it busy.

use crate::notify::{Notifier, Topics};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;

/// What a busy tab is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusyActivity {
    CommitCheckout,
    Stash(&'static str),
    /// kind (merge, cherryPick, revert), source label, commit count and
    /// the current branch.
    HistoryMutation {
        kind: &'static str,
        source: String,
        count: usize,
        branch: String,
    },
    Rebase {
        current_branch: Vec<u8>,
        onto: Vec<u8>,
    },
    Restack {
        root_branch: Vec<u8>,
    },
    ConflictPrediction,
    /// Staging, unstaging or discarding: "stage" or "discard".
    Changes(&'static str),
    Commit,
    /// A branch, tag or remote change: its kind (createBranch, ...), the
    /// reference name and whether it also checks the branch out.
    RefMutation {
        kind: &'static str,
        name: String,
        checkout: bool,
    },
    /// Reading what an operation will do before asking about it (its
    /// preview or plan): the operation's kind (merge, rebase, ...).
    Preparing(&'static str),
    /// Pulling `remote` into the current branch.
    Pull {
        remote: String,
    },
    /// Continuing, skipping or aborting a paused merge, rebase, cherry-pick
    /// or revert: "continue", "skip" or "abort".
    Sequencer(&'static str),
    /// Applying a patch file to the working tree.
    PatchApply,
    /// Moving a bisect on: Git checks out the next commit to test.
    Bisect,
    /// Putting the working tree back to a named snapshot.
    SnapshotRestore,
}

impl BusyActivity {
    /// What the busy overlay says: an l10n key and its arguments.
    pub fn label(&self) -> (&'static str, serde_json::Value) {
        use serde_json::{Value, json};
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        match self {
            Self::CommitCheckout => ("commitCheckoutBusy", Value::Null),
            Self::Stash(kind) => (
                match *kind {
                    "push" => "stashBusyPush",
                    "apply" => "stashBusyApply",
                    "pop" => "stashBusyPop",
                    "drop" => "stashBusyDrop",
                    "rename" => "stashBusyRename",
                    _ => "stashBusyAutoStashCheckout",
                },
                Value::Null,
            ),
            Self::HistoryMutation {
                kind,
                source,
                count,
                branch,
            } => match *kind {
                "merge" => (
                    "historyMutationBusyMerge",
                    json!({"source": source, "branch": branch}),
                ),
                "cherryPick" => (
                    "historyMutationBusyCherryPick",
                    json!({"count": count, "branch": branch}),
                ),
                _ => (
                    "historyMutationBusyRevert",
                    json!({"count": count, "branch": branch}),
                ),
            },
            Self::Rebase {
                current_branch,
                onto,
            } => (
                "rebaseBusy",
                json!({"branch": text(current_branch), "target": text(onto)}),
            ),
            Self::Restack { root_branch } => ("restackBusy", json!({"root": text(root_branch)})),
            Self::ConflictPrediction => ("conflictPredictionBusy", Value::Null),
            Self::Changes(kind) => (
                if *kind == "discard" {
                    "changesBusyDiscard"
                } else {
                    "changesBusyStage"
                },
                Value::Null,
            ),
            Self::Commit => ("commitBusy", Value::Null),
            Self::RefMutation {
                kind,
                name,
                checkout,
            } => match *kind {
                "createBranch" if *checkout => ("refBusyCreateCheckout", json!({"name": name})),
                "createBranch" => ("refBusyCreateBranch", json!({"name": name})),
                "checkoutBranch" => ("refBusyCheckout", json!({"name": name})),
                _ => ("refBusyUpdate", Value::Null),
            },
            Self::Preparing(kind) => (
                match *kind {
                    "merge" => "busyPreparingMerge",
                    "cherryPick" => "busyPreparingCherryPick",
                    "revert" => "busyPreparingRevert",
                    "rebase" => "busyPreparingRebase",
                    "restack" => "busyPreparingRestack",
                    "pull" => "busyPreparingPull",
                    _ => "busyPreparing",
                },
                Value::Null,
            ),
            Self::Pull { remote } => ("pullBusy", json!({"remote": remote})),
            Self::Sequencer(action) => (
                match *action {
                    "abort" => "sequencerBusyAbort",
                    "skip" => "sequencerBusySkip",
                    _ => "sequencerBusyContinue",
                },
                Value::Null,
            ),
            Self::PatchApply => ("patchApplyBusy", Value::Null),
            Self::Bisect => ("bisectBusy", Value::Null),
            Self::SnapshotRestore => ("snapshotRestoreBusy", Value::Null),
        }
    }
}

pub struct BusyOperation {
    id: u64,
    pub activity: BusyActivity,
    /// When it began (Unix milliseconds), so the overlay can say how long it runs.
    pub started_at_unix_ms: u64,
    pub blocking: bool,
    pub cancel: Option<Rc<dyn Fn()>>,
    pub canceling: Cell<bool>,
}

fn unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

pub struct BusyService {
    notifier: Notifier,
    operations: RefCell<HashMap<u64, Vec<Rc<BusyOperation>>>>,
    next: Cell<u64>,
}

impl BusyService {
    pub fn new(notifier: Notifier) -> Rc<Self> {
        Rc::new(Self {
            notifier,
            operations: RefCell::new(HashMap::new()),
            next: Cell::new(1),
        })
    }

    /// The latest blocking operation of `tab`.
    pub fn blocking_of(&self, tab: Option<u64>) -> Option<Rc<BusyOperation>> {
        self.operations.borrow().get(&tab?).and_then(|operations| {
            operations
                .iter()
                .rev()
                .find(|operation| operation.blocking)
                .cloned()
        })
    }

    /// The latest operation of `tab`, blocking or not: what the Compass names.
    pub fn latest_of(&self, tab: Option<u64>) -> Option<Rc<BusyOperation>> {
        self.operations
            .borrow()
            .get(&tab?)
            .and_then(|operations| operations.last().cloned())
    }

    pub fn is_blocked(&self, tab: Option<u64>) -> bool {
        self.blocking_of(tab).is_some()
    }

    pub fn is_busy(&self, tab: Option<u64>) -> bool {
        tab.is_some_and(|tab| {
            self.operations
                .borrow()
                .get(&tab)
                .is_some_and(|operations| !operations.is_empty())
        })
    }

    /// Asks the blocking operation of `tab` to stop.
    pub fn cancel(&self, tab: u64) {
        if let Some(operation) = self.blocking_of(Some(tab))
            && let Some(cancel) = operation.cancel.clone()
            && !operation.canceling.replace(true)
        {
            self.notifier.notify(Topics::OPERATIONS);
            cancel();
        }
    }

    /// Runs `operation` while `tab` is held with `activity`: the blocking
    /// form every workflow uses for work that changes or must read the
    /// repository undisturbed (the overlay names it, other commands wait).
    pub async fn hold<T>(
        &self,
        tab: Option<u64>,
        activity: BusyActivity,
        operation: impl Future<Output = T>,
    ) -> T {
        self.run(tab, activity, true, None, operation).await
    }

    /// Runs `operation` while `tab` is busy with `activity`.
    pub async fn run<T>(
        &self,
        tab: Option<u64>,
        activity: BusyActivity,
        blocking: bool,
        cancel: Option<Rc<dyn Fn()>>,
        operation: impl Future<Output = T>,
    ) -> T {
        let Some(tab) = tab else {
            return operation.await;
        };
        let id = self.next.get();
        self.next.set(id + 1);
        self.operations
            .borrow_mut()
            .entry(tab)
            .or_default()
            .push(Rc::new(BusyOperation {
                id,
                activity,
                started_at_unix_ms: unix_millis(),
                blocking,
                cancel,
                canceling: Cell::new(false),
            }));
        self.notifier.notify(Topics::OPERATIONS);
        struct Done<'a>(&'a BusyService, u64, u64);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                let mut operations = self.0.operations.borrow_mut();
                if let Some(list) = operations.get_mut(&self.1) {
                    list.retain(|operation| operation.id != self.2);
                    if list.is_empty() {
                        operations.remove(&self.1);
                    }
                }
                drop(operations);
                self.0.notifier.notify(Topics::OPERATIONS);
            }
        }
        let _done = Done(self, tab, id);
        operation.await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    #[test]
    fn a_running_commit_names_the_tab_without_blocking_it() {
        let busy = BusyService::new(Notifier::new());
        let mut run = pin!(busy.run(
            Some(7),
            BusyActivity::Commit,
            false,
            None,
            std::future::pending::<()>(),
        ));
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(run.as_mut().poll(&mut context), Poll::Pending));
        let latest = busy.latest_of(Some(7)).expect("the commit");
        assert_eq!(latest.activity.label().0, "commitBusy");
        assert!(busy.blocking_of(Some(7)).is_none());
        assert!(busy.latest_of(Some(8)).is_none());
    }

    #[test]
    fn staging_and_discarding_have_their_own_labels() {
        assert_eq!(BusyActivity::Changes("stage").label().0, "changesBusyStage");
        assert_eq!(
            BusyActivity::Changes("discard").label().0,
            "changesBusyDiscard"
        );
    }

    #[test]
    fn reference_changes_name_the_branch_they_switch_to() {
        let activity = |kind, checkout| BusyActivity::RefMutation {
            kind,
            name: "feature".to_owned(),
            checkout,
        };
        let (key, args) = activity("createBranch", true).label();
        assert_eq!(key, "refBusyCreateCheckout");
        assert_eq!(args["name"], "feature");
        assert_eq!(
            activity("createBranch", false).label().0,
            "refBusyCreateBranch"
        );
        assert_eq!(
            activity("checkoutBranch", false).label().0,
            "refBusyCheckout"
        );
        assert_eq!(activity("deleteTag", false).label().0, "refBusyUpdate");
    }

    #[test]
    fn holding_a_tab_blocks_it_names_the_work_and_says_when_it_began() {
        let busy = BusyService::new(Notifier::new());
        let before = unix_millis();
        let mut hold = pin!(busy.hold(
            Some(3),
            BusyActivity::Preparing("merge"),
            std::future::pending::<()>(),
        ));
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(hold.as_mut().poll(&mut context), Poll::Pending));
        let blocking = busy.blocking_of(Some(3)).expect("the held tab");
        assert_eq!(blocking.activity.label().0, "busyPreparingMerge");
        assert!(blocking.cancel.is_none());
        assert!(blocking.started_at_unix_ms >= before);
        assert!(busy.is_blocked(Some(3)));
        assert!(!busy.is_blocked(Some(4)));
    }

    #[test]
    fn a_finished_hold_releases_the_tab() {
        let busy = BusyService::new(Notifier::new());
        let mut hold = pin!(busy.hold(Some(3), BusyActivity::PatchApply, async { 7 }));
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(hold.as_mut().poll(&mut context), Poll::Ready(7)));
        assert!(!busy.is_busy(Some(3)));
    }

    #[test]
    fn every_blocking_activity_has_its_own_words() {
        let activities = [
            (BusyActivity::Preparing("merge"), "busyPreparingMerge"),
            (
                BusyActivity::Preparing("cherryPick"),
                "busyPreparingCherryPick",
            ),
            (BusyActivity::Preparing("revert"), "busyPreparingRevert"),
            (BusyActivity::Preparing("rebase"), "busyPreparingRebase"),
            (BusyActivity::Preparing("restack"), "busyPreparingRestack"),
            (BusyActivity::Preparing("pull"), "busyPreparingPull"),
            (BusyActivity::Preparing("stash"), "busyPreparing"),
            (
                BusyActivity::Pull {
                    remote: "origin".to_owned(),
                },
                "pullBusy",
            ),
            (BusyActivity::Sequencer("continue"), "sequencerBusyContinue"),
            (BusyActivity::Sequencer("skip"), "sequencerBusySkip"),
            (BusyActivity::Sequencer("abort"), "sequencerBusyAbort"),
            (BusyActivity::PatchApply, "patchApplyBusy"),
            (BusyActivity::Bisect, "bisectBusy"),
            (BusyActivity::SnapshotRestore, "snapshotRestoreBusy"),
        ];
        let english = include_str!("../../../../l10n/app_en.arb");
        let german = include_str!("../../../../l10n/app_de.arb");
        for (activity, key) in activities {
            assert_eq!(activity.label().0, key);
            let entry = format!("\"{key}\":");
            assert!(english.contains(&entry), "{key} in English");
            assert!(german.contains(&entry), "{key} in German");
        }
        let (_, args) = BusyActivity::Pull {
            remote: "origin".to_owned(),
        }
        .label();
        assert_eq!(args["remote"], "origin");
    }
}
