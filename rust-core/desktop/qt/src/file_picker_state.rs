//! Projects the workbench file pickers to QML (`Store.filePicker`).
//!
//! On Linux QML asks this object instead of opening a Qt Quick dialog; the
//! service runs the desktop portal off the GUI thread and the driver emits
//! `finished` once per request. `portal` is false on macOS and Windows,
//! where QML keeps Qt's own (native) dialogs.

use gitlama_workbench::file_picker::{
    FilePickerService, NameFilter, PickerMode, PickerRequest, PickerSlot,
};
use qtbridge::qobject;
use serde_json::Value;
use std::path::PathBuf;
use std::rc::Rc;

/// The most name filters one request passes on.
const MAX_FILTERS: usize = 16;
/// The longest text field QML may pass (title, name, folder, suffix).
const MAX_TEXT: usize = 4096;

#[qobject(ConvertToCamelCase)]
mod file_picker_state {
    use super::*;

    #[derive(Default)]
    pub struct FilePickerState {
        service: Option<Rc<FilePickerService>>,
        pub(crate) portal: bool,
    }

    impl FilePickerState {
        qproperty!("portal", Member = portal, Notify = portal_changed);

        #[qsignal]
        pub fn portal_changed(&mut self);

        /// Picker `picker` answered: `status` is selected, canceled,
        /// unavailable (open Qt's dialog instead) or failed; `path` is the
        /// chosen local path when selected.
        #[qsignal]
        pub fn finished(&mut self, picker: String, status: String, path: String);

        /// A bridge over `service`.
        pub fn new(service: Rc<FilePickerService>) -> Self {
            Self {
                portal: service.uses_native_chooser(),
                service: Some(service),
            }
        }

        /// Opens picker `picker` in `mode` (openFile, saveFile, openFolder)
        /// with `options` {title, suggestedName, currentFolder, nameFilters,
        /// defaultSuffix}. False when the picker is already open or the
        /// request is invalid; otherwise `finished` follows exactly once,
        /// unless `cancel` withdraws it.
        #[qslot]
        fn open(&self, picker: String, mode: String, options: Value) -> bool {
            let options = crate::json::integral_numbers(options);
            let (Some(service), Some(slot), Some(request)) = (
                self.service.as_ref(),
                PickerSlot::parse(&picker),
                parse_request(&mode, &options),
            ) else {
                return false;
            };
            service.request(slot, request)
        }

        /// Withdraws picker `picker`'s open request; it never answers.
        #[qslot]
        fn cancel(&self, picker: String) {
            if let (Some(service), Some(slot)) = (self.service.as_ref(), PickerSlot::parse(&picker))
            {
                service.cancel(slot);
            }
        }

        /// Whether picker `picker` waits for an answer.
        #[qslot]
        fn is_open(&self, picker: String) -> bool {
            match (self.service.as_ref(), PickerSlot::parse(&picker)) {
                (Some(service), Some(slot)) => service.is_open(slot),
                _ => false,
            }
        }

        /// Emits the answers that arrived (the driver, on `Topics::PICKERS`).
        pub fn deliver(&mut self) {
            let Some(service) = self.service.clone() else {
                return;
            };
            for (slot, outcome) in service.take_finished() {
                let path = match &outcome {
                    gitlama_workbench::file_picker::PickerOutcome::Selected(path) => {
                        path.to_string_lossy().into_owned()
                    }
                    _ => String::new(),
                };
                self.finished(slot.key().to_owned(), outcome.status().to_owned(), path);
            }
        }
    }
}

/// The request QML describes, validated at the boundary.
fn parse_request(mode: &str, options: &Value) -> Option<PickerRequest> {
    let mode = match mode {
        "openFile" => PickerMode::OpenFile,
        "saveFile" => PickerMode::SaveFile,
        "openFolder" => PickerMode::OpenFolder,
        _ => return None,
    };
    let text = |key: &str| -> Option<String> {
        match options.get(key) {
            None | Some(Value::Null) => Some(String::new()),
            Some(Value::String(text)) if text.len() <= MAX_TEXT && !text.contains('\0') => {
                Some(text.clone())
            }
            Some(_) => None,
        }
    };
    let mut request = PickerRequest::new(mode);
    request.title = text("title")?;
    request.suggested_name = text("suggestedName")?;
    request.default_suffix = text("defaultSuffix")?;
    let folder = text("currentFolder")?;
    request.current_folder = (!folder.is_empty()).then(|| PathBuf::from(folder));
    request.filters = match options.get("nameFilters") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(filters)) if filters.len() <= MAX_FILTERS => filters
            .iter()
            .filter_map(Value::as_str)
            .filter_map(NameFilter::parse)
            .collect(),
        Some(_) => return None,
    };
    Some(request)
}

pub use file_picker_state::FilePickerState;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn qml_options_become_a_request() {
        let request = parse_request(
            "saveFile",
            &json!({
                "title": "",
                "suggestedName": "release.zip",
                "currentFolder": "/home/me/Downloads",
                "nameFilters": ["*.zip"],
                "defaultSuffix": "zip",
            }),
        )
        .unwrap();
        assert_eq!(request.mode(), PickerMode::SaveFile);
        assert_eq!(request.suggested_name, "release.zip");
        assert_eq!(
            request.current_folder,
            Some(PathBuf::from("/home/me/Downloads"))
        );
        assert_eq!(request.filters.len(), 1);
        assert_eq!(request.default_suffix, "zip");
        let folder = parse_request("openFolder", &json!({})).unwrap();
        assert_eq!(folder.mode(), PickerMode::OpenFolder);
        assert_eq!(folder.current_folder, None);
    }

    #[test]
    fn invalid_modes_and_options_are_refused() {
        assert!(parse_request("delete", &json!({})).is_none());
        assert!(parse_request("openFile", &json!({"title": 3})).is_none());
        assert!(parse_request("openFile", &json!({"nameFilters": "*.zip"})).is_none());
        assert!(parse_request("openFile", &json!({"suggestedName": "a\u{0}b"})).is_none());
        let many: Vec<_> = (0..=MAX_FILTERS).map(|i| format!("*.{i}")).collect();
        assert!(parse_request("openFile", &json!({"nameFilters": many})).is_none());
    }
}
