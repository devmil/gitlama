//! The XDG desktop portal's file chooser (`org.freedesktop.portal.FileChooser`).
//!
//! Every current Linux desktop provides it: GNOME, KDE, and Hyprland, Sway and
//! other compositors through their GTK or KDE backend. One request is one
//! private D-Bus connection: subscribe to the request's `Response` before the
//! call, call `OpenFile` or `SaveFile` (folders are `OpenFile` with
//! `directory`), then wait for the answer while polling the cancel flag; a
//! canceled request closes the portal's dialog. Paths and URIs are never
//! logged.

use super::{FileChooser, PickerMode, PickerOutcome, PickerRequest};
use dbus::arg::{PropMap, RefArg, Variant};
use dbus::blocking::Connection;
use dbus::channel::Channel;
use dbus::message::MatchRule;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";
/// Bounds the method call itself; the dialog's answer arrives later as a
/// signal and waits for the person.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);
/// The longest URI accepted from the portal.
const MAX_URI: usize = 32 * 1024;

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

type Response = Arc<Mutex<Option<(u32, PropMap)>>>;

/// The portal on the session bus, or on a given bus address (tests).
pub struct PortalChooser {
    address: Option<String>,
}

impl PortalChooser {
    /// The desktop session's portal.
    pub fn session() -> Self {
        Self { address: None }
    }

    /// The portal on the bus at `address`.
    pub fn at(address: impl Into<String>) -> Self {
        Self {
            address: Some(address.into()),
        }
    }

    fn connect(&self) -> Option<Connection> {
        match &self.address {
            None => Connection::new_session().ok(),
            Some(address) => {
                let mut channel = Channel::open_private(address).ok()?;
                channel.register().ok()?;
                Some(Connection::from(channel))
            }
        }
    }
}

impl FileChooser for PortalChooser {
    fn choose(&self, request: &PickerRequest, canceled: &AtomicBool) -> PickerOutcome {
        let Some(connection) = self.connect() else {
            return PickerOutcome::Unavailable;
        };
        run(&connection, request, canceled)
    }
}

fn run(connection: &Connection, request: &PickerRequest, canceled: &AtomicBool) -> PickerOutcome {
    let token = format!(
        "gitlama{}_{}",
        std::process::id(),
        NEXT_TOKEN.fetch_add(1, Ordering::Relaxed)
    );
    // The portal derives the request path from our bus name and the token;
    // subscribing before the call means a fast answer is never missed.
    let sender = connection
        .unique_name()
        .trim_start_matches(':')
        .replace('.', "_");
    let expected = format!("{OBJECT}/request/{sender}/{token}");
    let response: Response = Arc::new(Mutex::new(None));
    if subscribe(connection, &expected, &response).is_none() {
        return PickerOutcome::Unavailable;
    }

    let (method, options) = options(request, token);
    let proxy = connection.with_proxy(DESTINATION, OBJECT, CALL_TIMEOUT);
    // No parent window handle: the portal centers its own dialog.
    let call: Result<(dbus::Path<'static>,), _> =
        proxy.method_call(CHOOSER, method, ("", request.title.as_str(), options));
    let Ok((handle,)) = call else {
        // No portal, or one without a file chooser backend.
        return PickerOutcome::Unavailable;
    };
    if *handle != *expected && subscribe(connection, &handle, &response).is_none() {
        // Portals before 0.9 ignore the token and choose their own path.
        close(connection, &handle);
        return PickerOutcome::Failed;
    }

    loop {
        if canceled.load(Ordering::Acquire) {
            close(connection, &handle);
            return PickerOutcome::Canceled;
        }
        if connection.process(POLL).is_err() {
            return PickerOutcome::Failed;
        }
        let answer = match response.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => return PickerOutcome::Failed,
        };
        if let Some((code, results)) = answer {
            return outcome(code, &results);
        }
    }
}

/// The portal method and its options for `request`.
fn options(request: &PickerRequest, token: String) -> (&'static str, PropMap) {
    let mut options = PropMap::new();
    options.insert("handle_token".to_owned(), Variant(Box::new(token)));
    options.insert("modal".to_owned(), Variant(Box::new(true)));
    let filters: Vec<(String, Vec<(u32, String)>)> = request
        .filters
        .iter()
        .map(|filter| {
            // 0: a glob pattern.
            let patterns = filter.patterns.iter().map(|p| (0, p.clone())).collect();
            (filter.label.clone(), patterns)
        })
        .collect();
    if let Some(first) = filters.first().cloned() {
        options.insert("current_filter".to_owned(), Variant(Box::new(first)));
        options.insert("filters".to_owned(), Variant(Box::new(filters)));
    }
    if let Some(folder) = request
        .current_folder
        .as_ref()
        .filter(|folder| folder.is_absolute() && folder.is_dir())
    {
        // A NUL-terminated byte string.
        let mut bytes = folder.as_os_str().as_bytes().to_vec();
        if !bytes.contains(&0) {
            bytes.push(0);
            options.insert("current_folder".to_owned(), Variant(Box::new(bytes)));
        }
    }
    let method = match request.mode() {
        PickerMode::OpenFile => "OpenFile",
        PickerMode::OpenFolder => {
            options.insert("directory".to_owned(), Variant(Box::new(true)));
            "OpenFile"
        }
        PickerMode::SaveFile => {
            if !request.suggested_name.is_empty() {
                options.insert(
                    "current_name".to_owned(),
                    Variant(Box::new(request.suggested_name.clone())),
                );
            }
            "SaveFile"
        }
    };
    (method, options)
}

fn subscribe(connection: &Connection, path: &str, response: &Response) -> Option<()> {
    let path = dbus::Path::new(path.to_owned()).ok()?;
    let rule = MatchRule::new_signal(REQUEST, "Response").with_path(path);
    let slot = Arc::clone(response);
    connection
        .add_match(rule, move |answer: (u32, PropMap), _, _| {
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(answer);
            }
            false
        })
        .ok()
        .map(|_| ())
}

fn close(connection: &Connection, handle: &dbus::Path<'static>) {
    let proxy = connection.with_proxy(DESTINATION, handle.clone(), CALL_TIMEOUT);
    let _: Result<(), _> = proxy.method_call(REQUEST, "Close", ());
}

/// Response codes: 0 chosen, 1 canceled by the person, 2 ended otherwise.
fn outcome(code: u32, results: &PropMap) -> PickerOutcome {
    match code {
        0 => results
            .get("uris")
            .and_then(|uris| uris.0.as_iter())
            .and_then(|mut uris| uris.next().and_then(|uri| uri.as_str().map(str::to_owned)))
            .and_then(|uri| path_from_file_uri(&uri))
            .map_or(PickerOutcome::Failed, PickerOutcome::Selected),
        1 => PickerOutcome::Canceled,
        _ => PickerOutcome::Failed,
    }
}

/// The local path of a `file://` URI. Anything else (another host, a
/// relative path, an embedded NUL, a broken escape) is rejected.
pub fn path_from_file_uri(uri: &str) -> Option<PathBuf> {
    let encoded = uri.strip_prefix("file://")?;
    // `file://localhost/...` names the same file as `file:///...`.
    let encoded = encoded.strip_prefix("localhost").unwrap_or(encoded);
    if !encoded.starts_with('/') || encoded.len() > MAX_URI {
        return None;
    }
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut input = encoded.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = input.next().and_then(hex_value)?;
            let low = input.next().and_then(hex_value)?;
            bytes.push(high << 4 | low);
        } else {
            bytes.push(byte);
        }
    }
    if bytes.contains(&0) {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_picker::NameFilter;
    use dbus::Message;
    use dbus::channel::{MatchingReceiver, Sender};
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    #[test]
    fn file_uris_decode_to_local_paths() {
        assert_eq!(
            path_from_file_uri("file:///home/me/Downloads/Report%20Q3%20%C3%BC.zip"),
            Some(PathBuf::from("/home/me/Downloads/Report Q3 ü.zip"))
        );
        assert_eq!(
            path_from_file_uri("file://localhost/tmp/a.txt"),
            Some(PathBuf::from("/tmp/a.txt"))
        );
    }

    #[test]
    fn non_local_or_malformed_uris_are_rejected() {
        for uri in [
            "https://example.invalid/a.txt",
            "file://host/tmp/a.txt",
            "file://relative.txt",
            "/tmp/a.txt",
            "file:///tmp/a%2",
            "file:///tmp/a%zz",
            "file:///tmp/a%00b",
        ] {
            assert_eq!(path_from_file_uri(uri), None, "{uri}");
        }
    }

    /// A private `dbus-daemon` that activates no services (the host's real
    /// portal must not answer), stopped when dropped.
    struct PrivateBus {
        daemon: Child,
        address: String,
        config: PathBuf,
    }

    const BUS_CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

    impl PrivateBus {
        fn start() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let config = std::env::temp_dir().join(format!(
                "gitlama-portal-bus-{}-{}.conf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&config, BUS_CONFIG).unwrap();
            let mut daemon = Command::new("dbus-daemon")
                .arg(format!("--config-file={}", config.display()))
                .args(["--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("the portal tests need dbus-daemon");
            let mut address = String::new();
            BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            let address = address.trim().to_owned();
            assert!(!address.is_empty(), "dbus-daemon printed no address");
            Self {
                daemon,
                address,
                config,
            }
        }
    }

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
            let _ = std::fs::remove_file(&self.config);
        }
    }

    /// What the fake portal saw.
    #[derive(Default)]
    struct Seen {
        calls: Vec<(String, String, PropMap)>,
        closed: usize,
    }

    /// How the fake portal answers a request: `None` waits for `Close`.
    type Answer = Option<(u32, Vec<String>)>;

    /// A fake portal on `bus` answering each call with `answer`, until stopped.
    fn fake_portal(
        bus: &PrivateBus,
        answer: Answer,
    ) -> (
        Arc<Mutex<Seen>>,
        Arc<AtomicBool>,
        std::thread::JoinHandle<()>,
    ) {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let address = bus.address.clone();
        let thread = {
            let seen = Arc::clone(&seen);
            let stop = Arc::clone(&stop);
            let ready = Arc::clone(&ready);
            std::thread::spawn(move || {
                let mut channel = Channel::open_private(&address).unwrap();
                channel.register().unwrap();
                let connection = Connection::from(channel);
                connection
                    .request_name(DESTINATION, false, true, true)
                    .unwrap();
                connection.start_receive(
                    MatchRule::new_method_call(),
                    Box::new(move |call: Message, connection: &Connection| {
                        handle(call, connection, &seen, &answer);
                        true
                    }),
                );
                ready.store(true, Ordering::Release);
                while !stop.load(Ordering::Acquire) {
                    connection.process(Duration::from_millis(20)).unwrap();
                }
            })
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline, "the fake portal did not start");
            std::thread::sleep(Duration::from_millis(5));
        }
        (seen, stop, thread)
    }

    fn handle(call: Message, connection: &Connection, seen: &Mutex<Seen>, answer: &Answer) {
        let member = call.member().map(|m| m.to_string()).unwrap_or_default();
        if call.interface().as_deref() == Some(REQUEST) && member == "Close" {
            seen.lock().unwrap().closed += 1;
            let _ = connection.send(call.method_return());
            return;
        }
        let Ok((_, title, options)) = call.read3::<&str, &str, PropMap>() else {
            return;
        };
        let token = options
            .get("handle_token")
            .and_then(|token| token.0.as_str())
            .unwrap_or_default()
            .to_owned();
        let sender = call
            .sender()
            .map(|s| s.trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let handle = dbus::Path::new(format!("{OBJECT}/request/{sender}/{token}")).unwrap();
        seen.lock()
            .unwrap()
            .calls
            .push((member, title.to_owned(), options));
        let _ = connection.send(call.method_return().append1(handle.clone()));
        if let Some((code, uris)) = answer {
            let mut results = PropMap::new();
            results.insert("uris".to_owned(), Variant(Box::new(uris.clone())));
            let signal = Message::new_signal(handle.to_string(), REQUEST, "Response")
                .unwrap()
                .append2(*code, results);
            let _ = connection.send(signal);
        }
    }

    fn option_bool(options: &PropMap, key: &str) -> Option<bool> {
        options
            .get(key)
            .and_then(|value| value.0.as_u64())
            .map(|v| v != 0)
    }

    #[test]
    fn open_file_save_file_and_folder_reach_the_portal_and_return_paths() {
        let bus = PrivateBus::start();
        let (seen, stop, thread) = fake_portal(
            &bus,
            Some((
                0,
                vec!["file:///tmp/Chosen%20Folder/a%C3%BC.zip".to_owned()],
            )),
        );
        let chooser = PortalChooser::at(&bus.address);
        let canceled = AtomicBool::new(false);
        let folder = std::env::temp_dir();

        let mut save = PickerRequest::new(PickerMode::SaveFile);
        save.title = "Save archive".into();
        save.suggested_name = "release.zip".into();
        save.current_folder = Some(folder.clone());
        save.filters = vec![NameFilter::parse("ZIP (*.zip)").unwrap()];
        let open = PickerRequest::new(PickerMode::OpenFile);
        let mut directory = PickerRequest::new(PickerMode::OpenFolder);
        directory.current_folder = Some(folder.clone());
        for request in [&save, &open, &directory] {
            assert_eq!(
                chooser.choose(request, &canceled),
                PickerOutcome::Selected("/tmp/Chosen Folder/aü.zip".into())
            );
        }
        stop.store(true, Ordering::Release);
        thread.join().unwrap();

        let seen = seen.lock().unwrap();
        assert_eq!(seen.calls.len(), 3);
        let (method, title, options) = &seen.calls[0];
        assert_eq!(
            (method.as_str(), title.as_str()),
            ("SaveFile", "Save archive")
        );
        assert_eq!(
            options.get("current_name").and_then(|v| v.0.as_str()),
            Some("release.zip")
        );
        let mut expected_folder = folder.as_os_str().as_bytes().to_vec();
        expected_folder.push(0);
        let folder_bytes = |options: &PropMap| -> Option<Vec<u8>> {
            options.get("current_folder").and_then(|value| {
                value
                    .0
                    .as_iter()
                    .map(|bytes| bytes.filter_map(|b| b.as_u64().map(|b| b as u8)).collect())
            })
        };
        assert_eq!(folder_bytes(options), Some(expected_folder.clone()));
        assert!(options.contains_key("filters"));
        assert!(options.contains_key("current_filter"));
        let (method, _, options) = &seen.calls[1];
        assert_eq!(method, "OpenFile");
        assert_eq!(option_bool(options, "directory"), None);
        let (method, _, options) = &seen.calls[2];
        assert_eq!(method, "OpenFile");
        assert_eq!(option_bool(options, "directory"), Some(true));
        assert_eq!(folder_bytes(options), Some(expected_folder));
        assert_eq!(seen.closed, 0);
    }

    #[test]
    fn a_canceled_dialog_and_a_failed_or_foreign_answer_are_not_selections() {
        for (answer, expected) in [
            ((1, vec![]), PickerOutcome::Canceled),
            ((2, vec![]), PickerOutcome::Failed),
            ((0, vec![]), PickerOutcome::Failed),
            (
                (0, vec!["https://example.invalid/a".to_owned()]),
                PickerOutcome::Failed,
            ),
        ] {
            let bus = PrivateBus::start();
            let (_, stop, thread) = fake_portal(&bus, Some(answer));
            let outcome = PortalChooser::at(&bus.address).choose(
                &PickerRequest::new(PickerMode::OpenFile),
                &AtomicBool::new(false),
            );
            stop.store(true, Ordering::Release);
            thread.join().unwrap();
            assert_eq!(outcome, expected);
        }
    }

    #[test]
    fn canceling_closes_the_portal_request() {
        let bus = PrivateBus::start();
        let (seen, stop, thread) = fake_portal(&bus, None);
        let canceled = Arc::new(AtomicBool::new(false));
        let chooser = PortalChooser::at(&bus.address);
        let worker = {
            let canceled = Arc::clone(&canceled);
            std::thread::spawn(move || {
                chooser.choose(&PickerRequest::new(PickerMode::OpenFolder), &canceled)
            })
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while seen.lock().unwrap().calls.is_empty() {
            assert!(Instant::now() < deadline, "the portal was not called");
            std::thread::sleep(Duration::from_millis(5));
        }
        canceled.store(true, Ordering::Release);
        assert_eq!(worker.join().unwrap(), PickerOutcome::Canceled);
        stop.store(true, Ordering::Release);
        thread.join().unwrap();
        assert_eq!(seen.lock().unwrap().closed, 1);
    }

    #[test]
    fn without_a_portal_the_request_is_unavailable() {
        let bus = PrivateBus::start();
        // Nothing owns the portal's name on this bus.
        let outcome = PortalChooser::at(&bus.address).choose(
            &PickerRequest::new(PickerMode::OpenFolder),
            &AtomicBool::new(false),
        );
        assert_eq!(outcome, PickerOutcome::Unavailable);
        let missing = PortalChooser::at("unix:path=/nonexistent/gitlama-test-bus").choose(
            &PickerRequest::new(PickerMode::OpenFolder),
            &AtomicBool::new(false),
        );
        assert_eq!(missing, PickerOutcome::Unavailable);
    }
}
