//! Messages for the status bar and failure dialogs, and other one-shot window events.

use crate::notify::{Notifier, Topics};
use crate::session::{FailureCode, SessionError};
use serde_json::{Value, json};
use std::cell::RefCell;

/// A one-shot event for the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// A status bar message: `key` names the localized text, `args` fill it.
    /// An error also opens the failure dialog.
    Status {
        key: String,
        args: Value,
        error: bool,
    },
}

#[derive(Default)]
pub struct Notices {
    queue: RefCell<Vec<Notice>>,
    notifier: Notifier,
}

impl Notices {
    pub fn new(notifier: Notifier) -> Self {
        Self {
            queue: RefCell::new(Vec::new()),
            notifier,
        }
    }

    pub fn status(&self, key: &str, args: Value) {
        self.push(Notice::Status {
            key: key.to_owned(),
            args,
            error: false,
        });
    }

    pub fn error(&self, key: &str, args: Value) {
        self.push(Notice::Status {
            key: key.to_owned(),
            args,
            error: true,
        });
    }

    pub fn session_error(&self, operation: &str, error: SessionError) {
        self.operation_error(operation, error.code());
    }

    pub fn operation_error(&self, operation: &str, code: FailureCode) {
        self.error(
            "operationFailureWithReason",
            failure_args(operation, failure_reason_key(code)),
        );
    }

    pub fn failure_status(&self, operation: &str, reason: &str) {
        self.status(
            "operationFailureWithReason",
            failure_args(operation, reason),
        );
    }

    pub fn push(&self, notice: Notice) {
        self.queue.borrow_mut().push(notice);
        self.notifier.notify(Topics::EVENTS);
    }

    pub fn take(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.queue.borrow_mut())
    }
}

fn failure_args(operation: &str, reason: &str) -> Value {
    json!({"operation": {"l10n": operation}, "reason": {"l10n": reason}})
}

/// The reason part of a session failure message (operationFailureReason).
pub fn failure_reason_key(code: FailureCode) -> &'static str {
    match code {
        FailureCode::Canceled => "operationFailureCanceled",
        FailureCode::TooLarge => "operationFailureLimit",
        FailureCode::TimedOut => "operationFailureTimeout",
        FailureCode::PermissionDenied => "repositoryPermissionDenied",
        FailureCode::MissingGit => "gitUnavailable",
        FailureCode::MissingObject => "operationFailureMissingObject",
        FailureCode::InvalidOptions | FailureCode::InvalidOutput => {
            "operationFailureInvalidRequest"
        }
        FailureCode::Capacity => "operationFailureBusy",
        FailureCode::RemoteDisconnected => "remoteCommandDisconnected",
        FailureCode::RemoteNotOffered => "remoteCommandUnsupported",
        FailureCode::RemoteWriteNotPermitted => "remoteCommandWritesUnavailable",
        _ => "operationFailureRead",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_failures_preserve_localization_and_dialog_policy() {
        let notices = Notices::default();
        notices.operation_error("transferFailed", FailureCode::RemoteDisconnected);
        notices.failure_status(
            "refMutationFailed",
            failure_reason_key(FailureCode::TimedOut),
        );
        let messages = notices.take();
        assert_eq!(
            messages,
            [
                Notice::Status {
                    key: "operationFailureWithReason".into(),
                    args: json!({"operation":{"l10n":"transferFailed"}, "reason":{"l10n":"remoteCommandDisconnected"}}),
                    error: true
                },
                Notice::Status {
                    key: "operationFailureWithReason".into(),
                    args: json!({"operation":{"l10n":"refMutationFailed"}, "reason":{"l10n":"operationFailureTimeout"}}),
                    error: false
                },
            ]
        );
    }
}
