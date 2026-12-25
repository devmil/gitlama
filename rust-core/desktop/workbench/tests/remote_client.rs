//! The remote client against the real helper binary: handshake, open, events, a read, a
//! recorded write and its lookup. The helper runs directly (`--stdio`) in a private home; no
//! SSH is involved.

use futures::future::{FutureExt, LocalBoxFuture};
use gitlama_application::wire::contract::RemoteCapability;
use gitlama_contract::diff::{NativeDiffLayout, NativeDiffRowKind};
use gitlama_contract::domain::path_identity::{
    NativePathIdentity, NativePathPlatform, NativeRemoteAuthority,
};
use gitlama_contract::remote_pending::NativeRemotePendingOperation;
use gitlama_core::api::*;
use gitlama_workbench::backend::SessionCalls;
use gitlama_workbench::remote::calls::{Ledger, RemoteSessions};
use gitlama_workbench::remote::channel::Channel;
use gitlama_workbench::remote::process::RemoteProcess;
use gitlama_workbench::rt::{self, Runtime};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

fn helper() -> Option<PathBuf> {
    let target =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/gitlama-remote-helper");
    target.is_file().then_some(target)
}

fn git(directory: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[derive(Default)]
struct MemoryLedger {
    records: RefCell<Vec<NativeRemotePendingOperation>>,
}

impl Ledger for MemoryLedger {
    fn record(
        &self,
        operation: NativeRemotePendingOperation,
    ) -> LocalBoxFuture<'static, Result<(), ()>> {
        self.records.borrow_mut().push(operation);
        async { Ok(()) }.boxed_local()
    }
}

fn run<T: 'static>(runtime: &Runtime, future: impl Future<Output = T> + 'static) -> T {
    let result = Rc::new(RefCell::new(None));
    let out = Rc::clone(&result);
    rt::spawn_detached(async move {
        *out.borrow_mut() = Some(future.await);
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    while result.borrow().is_none() {
        assert!(Instant::now() < deadline, "timed out");
        runtime.run_until_stalled();
        std::thread::sleep(Duration::from_millis(2));
    }
    result.borrow_mut().take().unwrap()
}

/// A PNG of incompressible noise, so its size follows from its dimensions.
fn noise_png(side: u32, mut seed: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_fn(side, side, |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let [red, green, blue, _] = seed.to_le_bytes();
        image::Rgba([red, green, blue, 255])
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

fn head(repository: &Path) -> String {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repository)
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Image changes of a repository on another computer: the helper returns stored bytes in
/// pages and this computer decodes them, for Changes and for History.
fn reads_image_changes(
    runtime: &Runtime,
    calls: &Rc<dyn SessionCalls>,
    session: u64,
    repository: &Path,
    [before, after, added]: &[Vec<u8>; 3],
    [first, second]: [String; 2],
) {
    const LIMIT: u32 = 8 * 1024 * 1024;
    assert!(added.len() > 1024 * 1024, "spans several pages");
    let side = |image: &Option<gitlama_contract::image_decoder::NativeDecodedImage>| {
        image
            .as_ref()
            .map(|image| (image.width, image.encoded_bytes))
    };
    let size = |png: &Vec<u8>, width: u32| Some((width, png.len() as u64));
    let working = |old: Option<&str>, new: Option<&str>, limit: u32| {
        run(
            runtime,
            calls.repository_session_working_image_diff(
                session,
                1,
                NativeStagingSide::Unstaged,
                old.map(|path| path.as_bytes().to_vec()),
                new.map(|path| path.as_bytes().to_vec()),
                limit,
            ),
        )
        .expect("working image")
    };

    let untracked = working(None, Some("added.png"), LIMIT);
    assert_eq!(untracked.failure, None);
    assert_eq!(untracked.decode_failure, None);
    assert_eq!(side(&untracked.old), None);
    assert_eq!(side(&untracked.new), size(added, 700));
    assert_eq!(
        untracked.new.unwrap().rgba,
        image::load_from_memory(added)
            .unwrap()
            .into_rgba8()
            .into_raw(),
        "the pages are joined in order"
    );

    let modified = working(Some("image.png"), Some("image.png"), LIMIT);
    assert_eq!(modified.failure, None);
    assert_eq!(side(&modified.old), size(after, 24));
    assert_eq!(side(&modified.new), size(before, 16));

    let refused = working(None, Some("added.png"), 1024);
    assert!(refused.failure.is_some(), "larger than asked for");
    assert!(refused.new.is_none());
    let text = working(None, Some("README.md"), LIMIT);
    assert_eq!(text.failure, None);
    assert!(text.decode_failure.is_some(), "text is not an image");

    let committed = |old: Option<String>, new: String, [old_path, new_path]: [Option<&str>; 2]| {
        run(
            runtime,
            calls.repository_session_image_diff(
                session,
                1,
                old,
                new,
                old_path.map(|path| path.as_bytes().to_vec()),
                new_path.map(|path| path.as_bytes().to_vec()),
                LIMIT,
            ),
        )
        .expect("committed image")
    };
    let both = [Some("image.png"); 2];
    let changed = committed(Some(first.clone()), second.clone(), both);
    assert_eq!(changed.failure, None);
    assert_eq!(side(&changed.old), size(before, 16));
    assert_eq!(side(&changed.new), size(after, 24));
    // The parent does not hold an added image, nor the commit a deleted one.
    // The paths come from the image row of the shown diff, as in History.
    let shown = |path: &str| {
        let page = run(
            runtime,
            calls.repository_session_commit_diff_load(
                session,
                1,
                NativeCommitDiffOptions {
                    commit: second.clone(),
                    first_parent: Some(first.clone()),
                    old_path: Some(path.as_bytes().to_vec()),
                    new_path: Some(path.as_bytes().to_vec()),
                    context_lines: 3,
                    whitespace: NativeDiffWhitespace::Preserve,
                    layout: NativeDiffLayout::Unified,
                    maximum_rows: 100,
                    force_text: false,
                },
            ),
        )
        .expect("diff")
        .page
        .expect("a page");
        let row = page
            .rows
            .into_iter()
            .find(|row| row.kind == NativeDiffRowKind::Image)
            .expect("an image row");
        [row.old_path, row.new_path].map(|path| path.map(|path| String::from_utf8(path).unwrap()))
    };
    let added_paths = shown("new.png");
    assert_eq!(added_paths, [None, Some("new.png".to_owned())]);
    let addition = committed(
        Some(first.clone()),
        second.clone(),
        added_paths.each_ref().map(Option::as_deref),
    );
    assert_eq!(addition.failure, None);
    assert_eq!(side(&addition.old), None);
    assert_eq!(side(&addition.new), size(after, 24));
    let deleted_paths = shown("old.png");
    assert_eq!(deleted_paths, [Some("old.png".to_owned()), None]);
    let deletion = committed(
        Some(first.clone()),
        second.clone(),
        deleted_paths.each_ref().map(Option::as_deref),
    );
    assert_eq!(deletion.failure, None);
    assert_eq!(side(&deletion.old), size(before, 16));
    assert_eq!(side(&deletion.new), None);
    let root = committed(None, first, both);
    assert_eq!(root.failure, None);
    assert_eq!(side(&root.old), None);
    assert_eq!(side(&root.new), size(before, 16));
    assert!(repository.join("added.png").is_file(), "reads only");
}

/// A diff tool runs here, on private copies of what the helper returned.
#[cfg(unix)]
fn opens_an_external_diff(
    runtime: &Runtime,
    calls: &Rc<dyn SessionCalls>,
    session: u64,
    images: &[Vec<u8>; 3],
    [first, second]: [String; 2],
) {
    use gitlama_contract::integrations::{
        NativeIntegrationDefinition, NativeIntegrationExecution, NativeIntegrationExecutionState,
        NativeIntegrationKind, NativeIntegrationLaunchMode,
    };
    let preview = |sides: (Option<Vec<u8>>, Option<Vec<u8>>)| {
        run(
            runtime,
            calls.repository_session_commit_external_diff_preview(
                session,
                1,
                Some(first.clone()),
                second.clone(),
                sides.0,
                sides.1,
                NativeIntegrationDefinition {
                    id: "fixture".to_owned(),
                    kind: NativeIntegrationKind::DiffTool,
                    executable: NativePathIdentity {
                        platform: NativePathPlatform::Unix,
                        units: "/bin/sh".bytes().map(u16::from).collect(),
                        remote: None,
                    },
                    arguments: ["-c", "test -f \"$0\" && test -f \"$1\""]
                        .into_iter()
                        .chain(["{diff_left}", "{diff_right}"])
                        .map(str::to_owned)
                        .collect(),
                    execution: NativeIntegrationExecution::Direct,
                    launch_mode: NativeIntegrationLaunchMode::Wait,
                    requires_confirmation: true,
                    timeout_seconds: 30,
                },
            ),
        )
        .expect("a call the remote backend serves")
        .preview
        .expect("a preview")
    };
    let sides = gitlama_workbench::inspector_actions::change_sides;
    for (kind, path, old, new) in [
        (
            "modified",
            "image.png",
            images[0].as_slice(),
            images[1].as_slice(),
        ),
        ("added", "new.png", &[], &images[1]),
        ("deleted", "old.png", &images[0], &[]),
    ] {
        let shown = preview(sides(kind, path, path));
        let copies = [&shown.arguments[2], &shown.arguments[3]].map(PathBuf::from);
        assert!(
            std::fs::read(&copies[0]).unwrap() == old,
            "{kind}: old side"
        );
        assert!(
            std::fs::read(&copies[1]).unwrap() == new,
            "{kind}: new side"
        );
        let ran = run(
            runtime,
            calls.repository_session_integration_execute(session, 1, shown.token, true),
        )
        .unwrap();
        assert_eq!(ran.state, NativeIntegrationExecutionState::Completed);
        assert!(
            !copies[0].exists() && !copies[1].exists(),
            "copies are gone"
        );
    }
    let declined = preview(sides("added", "", "new.png"));
    let canceled = run(
        runtime,
        calls.repository_session_integration_cancel(session, 1, declined.token),
    )
    .unwrap();
    assert!(canceled.accepted);
    assert!(!Path::new(&declined.arguments[3]).exists());
}

#[test]
fn the_client_reads_and_writes_through_the_real_helper() {
    let Some(helper) = helper() else {
        eprintln!("skipped: build gitlama-remote-helper first (cargo test runs it earlier)");
        return;
    };
    let root = std::env::temp_dir().join(format!(
        "gitlama-client-it-{}",
        gitlama_workbench::remote::model::random_hex32()
    ));
    let home = root.join("home");
    let repository = root.join("repository");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&repository).unwrap();
    git(&repository, &["init", "-q"]);
    git(&repository, &["config", "user.name", "Fixture"]);
    git(
        &repository,
        &["config", "user.email", "fixture@example.invalid"],
    );
    git(&repository, &["config", "commit.gpgsign", "false"]);
    std::fs::write(repository.join("README.md"), b"hello\n").unwrap();
    let images = [noise_png(16, 1), noise_png(24, 2), noise_png(700, 3)];
    std::fs::write(repository.join("image.png"), &images[0]).unwrap();
    std::fs::write(repository.join("old.png"), &images[0]).unwrap();
    git(&repository, &["add", "."]);
    git(&repository, &["commit", "-qm", "initial"]);
    let first = head(&repository);
    std::fs::write(repository.join("image.png"), &images[1]).unwrap();
    std::fs::write(repository.join("new.png"), &images[1]).unwrap();
    std::fs::remove_file(repository.join("old.png")).unwrap();
    git(&repository, &["add", "--all"]);
    git(&repository, &["commit", "-qm", "change the images"]);
    let revisions = [first, head(&repository)];
    std::fs::write(repository.join("image.png"), &images[0]).unwrap();
    std::fs::write(repository.join("added.png"), &images[2]).unwrap();
    std::fs::write(repository.join("README.md"), b"hello\nworld\n").unwrap();

    let runtime = Runtime::install();
    let environment = vec![
        ("HOME".to_owned(), home.display().to_string()),
        ("PATH".to_owned(), std::env::var("PATH").unwrap_or_default()),
        ("GIT_CONFIG_GLOBAL".to_owned(), "/dev/null".to_owned()),
        ("GIT_CONFIG_NOSYSTEM".to_owned(), "1".to_owned()),
    ];
    let (process, events) =
        RemoteProcess::start(&helper, &["--stdio".to_owned()], Some(&environment)).unwrap();
    let build_id = gitlama_core::api::remote_helper_build_id();
    let capabilities = [
        RemoteCapability::Read,
        RemoteCapability::ListDirectory,
        RemoteCapability::Stage,
    ]
    .into_iter()
    .collect();
    let channel = run(
        &runtime,
        Channel::connect(process, events, build_id, capabilities, None),
    )
    .expect("handshake");
    let helper_info = channel.helper();
    assert!(helper_info.capabilities.contains(&RemoteCapability::Read));
    let stage_offered = helper_info.capabilities.contains(&RemoteCapability::Stage);

    let authority = NativeRemoteAuthority {
        profile_id: "0123abcd-0000-4000-8000-0123456789ab".to_owned(),
        store_id: helper_info.store_id.clone(),
        account_uid: helper_info.account_uid.clone(),
    };
    let ledger = Rc::new(MemoryLedger::default());
    let next = Rc::new(std::cell::Cell::new(1_u64 << 62));
    let sessions = RemoteSessions::new(
        Rc::clone(&channel),
        authority.clone(),
        Rc::clone(&ledger) as Rc<dyn Ledger>,
        Rc::new(move || {
            next.set(next.get() + 1);
            next.get()
        }),
        Rc::new(|_| None),
        Rc::new(|_, _| {}),
    );
    let calls: Rc<dyn SessionCalls> = sessions.calls();

    // Listing starts at the private home.
    let page = run(&runtime, {
        let sessions = Rc::clone(&sessions);
        async move { sessions.list_directory(None, None).await }
    })
    .expect("listing");
    assert_eq!(
        page.directory,
        std::fs::canonicalize(&home)
            .unwrap()
            .display()
            .to_string()
            .into_bytes()
    );

    let path = std::fs::canonicalize(&repository)
        .unwrap()
        .display()
        .to_string()
        .into_bytes();
    let identity = NativePathIdentity {
        platform: NativePathPlatform::Unix,
        units: path.iter().map(|byte| u16::from(*byte)).collect(),
        remote: Some(authority.clone()),
    };
    let opened = run(
        &runtime,
        calls.repository_session_open_identity(identity, 1),
    )
    .expect("open");
    let session = opened.session.expect("a session");
    assert!(
        session.session_id > 1 << 62,
        "local identifiers are allocated here"
    );
    let worktree = session
        .snapshot
        .identity
        .as_ref()
        .unwrap()
        .worktree_root
        .clone();
    assert_eq!(
        worktree.remote,
        Some(authority.clone()),
        "host paths carry the authority"
    );

    let history = run(
        &runtime,
        calls.repository_session_history_load(session.session_id, 1, true, 50, false),
    )
    .expect("history");
    assert!(history.failure.is_none());

    reads_image_changes(
        &runtime,
        &calls,
        session.session_id,
        &repository,
        &images,
        revisions.clone(),
    );
    #[cfg(unix)]
    opens_an_external_diff(&runtime, &calls, session.session_id, &images, revisions);

    // Events arrive as publications and drain locally.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut seen = 0;
    while seen == 0 && Instant::now() < deadline {
        seen += run(
            &runtime,
            calls.repository_session_events(session.session_id, 1, 64),
        )
        .unwrap()
        .events
        .len();
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(seen > 0, "the helper published session events");
    assert!(stage_offered, "a helper with a usable store offers staging");
    {
        let request = NativeStagingRequest {
            request_id: 0,
            side: NativeStagingSide::Unstaged,
            scope: NativeStagingScope::Files,
            paths: vec![b"README.md".to_vec()],
            row_ids: Vec::new(),
        };
        let staged = run(
            &runtime,
            calls.repository_session_staging_execute(session.session_id, 1, request),
        )
        .expect("stage");
        assert_ne!(staged.state, NativeStagingExecutionState::Stale);
        let records = ledger.records.borrow().clone();
        assert!(
            records.len() >= 2,
            "recorded before execute and resolved after"
        );
        assert_eq!(records[0].state, "pending");
        assert_eq!(records.last().unwrap().state, "terminal");
        let looked = run(&runtime, {
            let sessions = Rc::clone(&sessions);
            let operation = records[0].clone();
            async move { sessions.lookup(&operation).await }
        })
        .expect("lookup");
        assert_eq!(looked.state, "terminal");
    }

    let closed = run(
        &runtime,
        calls.repository_session_close(session.session_id, 1),
    )
    .unwrap();
    assert!(closed.accepted);
    run(&runtime, {
        let channel = Rc::clone(&channel);
        async move { channel.close().await }
    });
    assert_eq!(channel.closed(), Some(None));
    let _ = std::fs::remove_dir_all(root);
}
