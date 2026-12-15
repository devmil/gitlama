//! The desktop's file and folder pickers.
//!
//! On Linux every picker asks the XDG desktop portal
//! (`org.freedesktop.portal.FileChooser`) directly, so the person always gets
//! their desktop's own chooser, whatever Qt platform theme the session sets or
//! the bundled Qt runtime lacks. The request runs on the blocking pool; its one
//! terminal answer (chosen, canceled, unavailable or failed) reaches the GUI
//! thread as a [`Topics::PICKERS`] change that the bridge drains with
//! [`FilePickerService::take_finished`].
//!
//! macOS and Windows keep Qt Quick Dialogs, which are native there: the
//! service has no chooser and QML opens its own dialog. On Linux the QML
//! dialog appears only when no portal answers ([`PickerOutcome::Unavailable`]).

use crate::notify::{Notifier, Topics};
use crate::rt;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "linux")]
pub mod portal;

/// The pickers the window opens; each has at most one request at a time.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PickerSlot {
    /// The destination of a commit's ZIP archive (Save).
    ArchiveDestination,
    /// The folder a workflow asks for: open, clone or initialize a repository.
    RepositoryFolder,
    /// A custom command's program (Open).
    CustomCommandProgram,
    /// A new worktree's folder.
    WorktreeFolder,
    /// The diagnostics export (Save).
    DiagnosticsDestination,
    /// The folder created patches are written to.
    PatchDestination,
    /// A patch to apply (Open).
    PatchFile,
    /// An external diff renderer's program (Open).
    DiffRendererProgram,
    /// A repository's icon image (Open).
    RepositoryIcon,
}

impl PickerSlot {
    pub const ALL: [PickerSlot; 9] = [
        PickerSlot::ArchiveDestination,
        PickerSlot::RepositoryFolder,
        PickerSlot::CustomCommandProgram,
        PickerSlot::WorktreeFolder,
        PickerSlot::DiagnosticsDestination,
        PickerSlot::PatchDestination,
        PickerSlot::PatchFile,
        PickerSlot::DiffRendererProgram,
        PickerSlot::RepositoryIcon,
    ];

    /// The name QML uses for the picker.
    pub fn key(self) -> &'static str {
        match self {
            PickerSlot::ArchiveDestination => "archiveDestination",
            PickerSlot::RepositoryFolder => "repositoryFolder",
            PickerSlot::CustomCommandProgram => "customCommandProgram",
            PickerSlot::WorktreeFolder => "worktreeFolder",
            PickerSlot::DiagnosticsDestination => "diagnosticsDestination",
            PickerSlot::PatchDestination => "patchDestination",
            PickerSlot::PatchFile => "patchFile",
            PickerSlot::DiffRendererProgram => "diffRendererProgram",
            PickerSlot::RepositoryIcon => "repositoryIcon",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.key() == key)
    }
}

/// What the picker chooses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickerMode {
    /// One existing file.
    OpenFile,
    /// A destination for a new file.
    SaveFile,
    /// One existing folder.
    OpenFolder,
}

/// One name filter, as Qt's `nameFilters` write it: `Label (*.a *.b)` or `*.a`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameFilter {
    pub label: String,
    /// Glob patterns such as `*.zip`.
    pub patterns: Vec<String>,
}

impl NameFilter {
    /// Parses a Qt name filter; `None` for one without a pattern.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (label, patterns) = match (text.rfind('('), text.strip_suffix(')')) {
            (Some(open), Some(inner)) if open < inner.len() => {
                (text[..open].trim(), &inner[open + 1..])
            }
            _ => (text, text),
        };
        let patterns: Vec<String> = patterns
            .split_whitespace()
            .filter(|pattern| pattern.len() <= 64 && !pattern.contains('\0'))
            .map(str::to_owned)
            .collect();
        if patterns.is_empty() || label.len() > 256 {
            return None;
        }
        let label = if label.is_empty() {
            patterns.join(" ")
        } else {
            label.to_owned()
        };
        Some(Self { label, patterns })
    }
}

/// One picker request.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PickerRequest {
    pub mode: Option<PickerMode>,
    /// The chooser's title; empty for the desktop's own.
    pub title: String,
    /// The file name a save picker suggests.
    pub suggested_name: String,
    /// The folder the picker starts in, when it exists.
    pub current_folder: Option<PathBuf>,
    pub filters: Vec<NameFilter>,
    /// Appended (with a dot) to a saved file name that has no extension, as
    /// Qt's `defaultSuffix`.
    pub default_suffix: String,
}

impl PickerRequest {
    pub fn new(mode: PickerMode) -> Self {
        Self {
            mode: Some(mode),
            ..Self::default()
        }
    }

    pub fn mode(&self) -> PickerMode {
        self.mode.unwrap_or(PickerMode::OpenFile)
    }
}

/// A picker's terminal answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PickerOutcome {
    /// An absolute local path.
    Selected(PathBuf),
    /// The person closed the picker without choosing.
    Canceled,
    /// No portal answers; QML opens its own dialog instead.
    Unavailable,
    /// The portal ended the request without a usable answer.
    Failed,
}

impl PickerOutcome {
    /// The status QML reads.
    pub fn status(&self) -> &'static str {
        match self {
            PickerOutcome::Selected(_) => "selected",
            PickerOutcome::Canceled => "canceled",
            PickerOutcome::Unavailable => "unavailable",
            PickerOutcome::Failed => "failed",
        }
    }
}

/// The native chooser. `choose` blocks until the person answers or
/// `canceled` is set, and runs off the GUI thread.
pub trait FileChooser: Send + Sync {
    fn choose(&self, request: &PickerRequest, canceled: &AtomicBool) -> PickerOutcome;
}

/// The platform's chooser: the desktop portal on Linux, none elsewhere.
pub fn platform_chooser() -> Option<Arc<dyn FileChooser>> {
    #[cfg(target_os = "linux")]
    {
        Some(Arc::new(portal::PortalChooser::session()))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

struct Active {
    request: u64,
    canceled: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    active: HashMap<PickerSlot, Active>,
    finished: VecDeque<(PickerSlot, PickerOutcome)>,
    next_request: u64,
    closed: bool,
}

/// Owns the native picker boundary: one request per picker, exactly one
/// delivered answer per request, nothing after cancellation or shutdown.
pub struct FilePickerService {
    chooser: Option<Arc<dyn FileChooser>>,
    notifier: Notifier,
    state: RefCell<State>,
    this: Weak<FilePickerService>,
}

impl FilePickerService {
    pub fn new(chooser: Option<Arc<dyn FileChooser>>, notifier: Notifier) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            chooser,
            notifier,
            state: RefCell::new(State::default()),
            this: this.clone(),
        })
    }

    /// Whether pickers go through the native chooser (Linux); otherwise QML
    /// opens Qt's dialog, which is native on macOS and Windows.
    pub fn uses_native_chooser(&self) -> bool {
        self.chooser.is_some()
    }

    /// Starts `request` for `slot`. Refused (false) without a chooser, after
    /// shutdown, or while the slot's previous request is still open: that
    /// request keeps its picker and answers once.
    pub fn request(&self, slot: PickerSlot, request: PickerRequest) -> bool {
        let Some(chooser) = self.chooser.clone() else {
            return false;
        };
        let canceled = Arc::new(AtomicBool::new(false));
        let id = {
            let mut state = self.state.borrow_mut();
            if state.closed || state.active.contains_key(&slot) {
                return false;
            }
            state.next_request += 1;
            let id = state.next_request;
            state.active.insert(
                slot,
                Active {
                    request: id,
                    canceled: Arc::clone(&canceled),
                },
            );
            id
        };
        let this = self.this.clone();
        rt::spawn_detached(async move {
            let default_suffix = request.default_suffix.clone();
            let mode = request.mode();
            let outcome = rt::blocking(move || chooser.choose(&request, &canceled)).await;
            let outcome = match outcome {
                PickerOutcome::Selected(path) if mode == PickerMode::SaveFile => {
                    PickerOutcome::Selected(with_default_suffix(path, &default_suffix))
                }
                other => other,
            };
            if let Some(service) = this.upgrade() {
                service.complete(slot, id, outcome);
            }
        });
        true
    }

    /// Withdraws `slot`'s open request: its chooser closes and its answer is
    /// never delivered.
    pub fn cancel(&self, slot: PickerSlot) {
        if let Some(active) = self.state.borrow_mut().active.remove(&slot) {
            active.canceled.store(true, Ordering::Release);
        }
    }

    /// Whether `slot` has an open request.
    pub fn is_open(&self, slot: PickerSlot) -> bool {
        self.state.borrow().active.contains_key(&slot)
    }

    /// The answers since the last call, in completion order.
    pub fn take_finished(&self) -> Vec<(PickerSlot, PickerOutcome)> {
        self.state.borrow_mut().finished.drain(..).collect()
    }

    /// Closes every open chooser and refuses further requests; late answers
    /// are dropped.
    pub fn shutdown(&self) {
        let mut state = self.state.borrow_mut();
        state.closed = true;
        state.finished.clear();
        for (_, active) in state.active.drain() {
            active.canceled.store(true, Ordering::Release);
        }
    }

    fn complete(&self, slot: PickerSlot, request: u64, outcome: PickerOutcome) {
        {
            let mut state = self.state.borrow_mut();
            if state.closed
                || state
                    .active
                    .get(&slot)
                    .is_none_or(|active| active.request != request)
            {
                return;
            }
            state.active.remove(&slot);
            state.finished.push_back((slot, outcome.clone()));
        }
        match outcome {
            PickerOutcome::Unavailable => {
                crate::diagnostics::info("FilePicker", "portal_unavailable", &[]);
            }
            PickerOutcome::Failed => {
                crate::diagnostics::warning("FilePicker", "portal_failed", &[]);
            }
            PickerOutcome::Selected(_) | PickerOutcome::Canceled => {}
        }
        self.notifier.notify(Topics::PICKERS);
    }
}

/// Appends `.suffix` to a file name without an extension.
fn with_default_suffix(path: PathBuf, suffix: &str) -> PathBuf {
    let suffix = suffix.trim_start_matches('.');
    if suffix.is_empty() || suffix.contains(['/', '\0']) || has_extension(&path) {
        return path;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

fn has_extension(path: &Path) -> bool {
    path.file_name().is_none() || path.extension().is_some_and(|ext| !ext.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rt::Runtime;
    use std::sync::Mutex;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// A chooser the test answers: each request waits for its answer or
    /// for cancellation.
    struct FakeChooser {
        requests: Mutex<Vec<PickerRequest>>,
        answers: Mutex<mpsc::Receiver<PickerOutcome>>,
        closed: AtomicBool,
    }

    impl FileChooser for FakeChooser {
        fn choose(&self, request: &PickerRequest, canceled: &AtomicBool) -> PickerOutcome {
            self.requests.lock().unwrap().push(request.clone());
            loop {
                if canceled.load(Ordering::Acquire) {
                    self.closed.store(true, Ordering::Release);
                    return PickerOutcome::Canceled;
                }
                if let Ok(answer) = self
                    .answers
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_millis(5))
                {
                    return answer;
                }
            }
        }
    }

    fn fixture() -> (
        Runtime,
        Rc<FilePickerService>,
        Arc<FakeChooser>,
        mpsc::Sender<PickerOutcome>,
        Notifier,
    ) {
        let runtime = Runtime::install();
        let (sender, receiver) = mpsc::channel();
        let chooser = Arc::new(FakeChooser {
            requests: Mutex::new(Vec::new()),
            answers: Mutex::new(receiver),
            closed: AtomicBool::new(false),
        });
        let notifier = Notifier::new();
        let service = FilePickerService::new(
            Some(Arc::clone(&chooser) as Arc<dyn FileChooser>),
            notifier.clone(),
        );
        (runtime, service, chooser, sender, notifier)
    }

    fn drive(runtime: &Runtime, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "timed out");
            runtime.run_until_stalled();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn wait_for_requests(runtime: &Runtime, chooser: &FakeChooser, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while chooser.requests.lock().unwrap().len() < count {
            assert!(Instant::now() < deadline, "the chooser was not asked");
            runtime.run_until_stalled();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn open_save_and_folder_requests_deliver_one_answer_each() {
        let (runtime, service, chooser, answers, notifier) = fixture();
        let mut save = PickerRequest::new(PickerMode::SaveFile);
        save.suggested_name = "release.zip".into();
        save.default_suffix = "zip".into();
        save.filters = vec![NameFilter::parse("*.zip").unwrap()];
        let cases = [
            (
                PickerSlot::ArchiveDestination,
                save,
                PickerOutcome::Selected("/tmp/out/release".into()),
                // A saved name without an extension takes the default suffix.
                PickerOutcome::Selected("/tmp/out/release.zip".into()),
            ),
            (
                PickerSlot::CustomCommandProgram,
                PickerRequest::new(PickerMode::OpenFile),
                PickerOutcome::Selected("/usr/bin/tool".into()),
                PickerOutcome::Selected("/usr/bin/tool".into()),
            ),
            (
                PickerSlot::WorktreeFolder,
                PickerRequest::new(PickerMode::OpenFolder),
                PickerOutcome::Canceled,
                PickerOutcome::Canceled,
            ),
        ];
        for (index, (slot, request, answer, expected)) in cases.into_iter().enumerate() {
            assert!(service.request(slot, request.clone()));
            assert!(service.is_open(slot));
            wait_for_requests(&runtime, &chooser, index + 1);
            assert_eq!(chooser.requests.lock().unwrap()[index], request);
            answers.send(answer).unwrap();
            let mut finished = Vec::new();
            drive(&runtime, || {
                finished.extend(service.take_finished());
                !finished.is_empty()
            });
            assert_eq!(finished, [(slot, expected)]);
            assert!(notifier.take().contains(Topics::PICKERS));
            assert!(!service.is_open(slot));
        }
    }

    #[test]
    fn a_second_request_for_an_open_picker_is_refused() {
        let (runtime, service, chooser, answers, _) = fixture();
        assert!(service.request(
            PickerSlot::RepositoryFolder,
            PickerRequest::new(PickerMode::OpenFolder)
        ));
        assert!(!service.request(
            PickerSlot::RepositoryFolder,
            PickerRequest::new(PickerMode::OpenFolder)
        ));
        wait_for_requests(&runtime, &chooser, 1);
        answers.send(PickerOutcome::Failed).unwrap();
        let mut finished = Vec::new();
        drive(&runtime, || {
            finished.extend(service.take_finished());
            !finished.is_empty()
        });
        assert_eq!(
            finished,
            [(PickerSlot::RepositoryFolder, PickerOutcome::Failed)]
        );
        assert_eq!(chooser.requests.lock().unwrap().len(), 1);
        // Answered, the picker opens again.
        assert!(service.request(
            PickerSlot::RepositoryFolder,
            PickerRequest::new(PickerMode::OpenFolder)
        ));
        service.shutdown();
    }

    #[test]
    fn a_canceled_request_closes_its_chooser_and_never_answers() {
        let (runtime, service, chooser, answers, notifier) = fixture();
        assert!(service.request(
            PickerSlot::WorktreeFolder,
            PickerRequest::new(PickerMode::OpenFolder)
        ));
        wait_for_requests(&runtime, &chooser, 1);
        service.cancel(PickerSlot::WorktreeFolder);
        drive(&runtime, || chooser.closed.load(Ordering::Acquire));
        runtime.run_until_stalled();
        // The withdrawn request's late answer is dropped; a new one answers.
        assert!(service.request(
            PickerSlot::WorktreeFolder,
            PickerRequest::new(PickerMode::OpenFolder)
        ));
        wait_for_requests(&runtime, &chooser, 2);
        answers
            .send(PickerOutcome::Selected("/srv/tree".into()))
            .unwrap();
        let mut finished = Vec::new();
        drive(&runtime, || {
            finished.extend(service.take_finished());
            !finished.is_empty()
        });
        assert_eq!(
            finished,
            [(
                PickerSlot::WorktreeFolder,
                PickerOutcome::Selected("/srv/tree".into())
            )]
        );
        assert!(notifier.take().contains(Topics::PICKERS));
    }

    #[test]
    fn answers_after_shutdown_are_dropped() {
        let (runtime, service, chooser, answers, notifier) = fixture();
        assert!(service.request(
            PickerSlot::CustomCommandProgram,
            PickerRequest::new(PickerMode::OpenFile)
        ));
        wait_for_requests(&runtime, &chooser, 1);
        service.shutdown();
        drive(&runtime, || chooser.closed.load(Ordering::Acquire));
        drop(answers);
        std::thread::sleep(Duration::from_millis(20));
        runtime.run_until_stalled();
        assert!(service.take_finished().is_empty());
        assert!(!notifier.take().contains(Topics::PICKERS));
        assert!(!service.request(
            PickerSlot::CustomCommandProgram,
            PickerRequest::new(PickerMode::OpenFile)
        ));
    }

    #[test]
    fn answers_after_the_service_is_gone_are_dropped() {
        let (runtime, service, chooser, answers, notifier) = fixture();
        assert!(service.request(
            PickerSlot::ArchiveDestination,
            PickerRequest::new(PickerMode::SaveFile)
        ));
        wait_for_requests(&runtime, &chooser, 1);
        drop(service);
        answers
            .send(PickerOutcome::Selected("/tmp/a".into()))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while runtime.pending_tasks() > 0 {
            assert!(Instant::now() < deadline, "the request never ended");
            runtime.run_until_stalled();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!notifier.take().contains(Topics::PICKERS));
    }

    #[test]
    fn without_a_chooser_qml_keeps_its_dialog() {
        let _runtime = Runtime::install();
        let service = FilePickerService::new(None, Notifier::new());
        assert!(!service.uses_native_chooser());
        assert!(!service.request(
            PickerSlot::WorktreeFolder,
            PickerRequest::new(PickerMode::OpenFolder)
        ));
    }

    #[test]
    fn slots_round_trip_and_unknown_keys_are_rejected() {
        for slot in PickerSlot::ALL {
            assert_eq!(PickerSlot::parse(slot.key()), Some(slot));
        }
        assert_eq!(PickerSlot::parse("other"), None);
    }

    #[test]
    fn qt_name_filters_parse_to_label_and_patterns() {
        assert_eq!(
            NameFilter::parse("*.zip"),
            Some(NameFilter {
                label: "*.zip".into(),
                patterns: vec!["*.zip".into()],
            })
        );
        assert_eq!(
            NameFilter::parse("Images (*.png *.jpg)"),
            Some(NameFilter {
                label: "Images".into(),
                patterns: vec!["*.png".into(), "*.jpg".into()],
            })
        );
        assert_eq!(NameFilter::parse("  "), None);
        assert_eq!(NameFilter::parse("Nothing ()"), None);
    }

    #[test]
    fn the_default_suffix_applies_only_to_names_without_an_extension() {
        assert_eq!(
            with_default_suffix("/a/release".into(), "zip"),
            PathBuf::from("/a/release.zip")
        );
        assert_eq!(
            with_default_suffix("/a/release.tar".into(), "zip"),
            PathBuf::from("/a/release.tar")
        );
        assert_eq!(
            with_default_suffix("/a/release".into(), ""),
            PathBuf::from("/a/release")
        );
        assert_eq!(
            with_default_suffix("/a/release".into(), ".zip"),
            PathBuf::from("/a/release.zip")
        );
    }
}
