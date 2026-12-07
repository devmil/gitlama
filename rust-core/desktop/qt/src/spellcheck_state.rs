//! Projects the workbench spell checker to `MeridianSpellCheck` in QML.
//!
//! The service owns the native boundary; this object only forwards QML's
//! synchronous calls, bumps `revision` so open fields check again after a word
//! is learned or ignored, and shows the settings whether checking works.

use gitlama_workbench::spellcheck::SpellCheckService;
use qtbridge::qobject;
use serde_json::Value;
use std::rc::Rc;

#[qobject(ConvertToCamelCase)]
mod spellcheck_state {
    use super::*;

    #[derive(Default)]
    pub struct SpellCheckState {
        service: Option<Rc<SpellCheckService>>,
        pub(crate) available: bool,
        pub(crate) revision: i32,
        /// {state, language, languages, localeLanguage,
        /// localeDictionaryMissing, distribution, installCommand, platform,
        /// chosenLanguages, missingLanguages}
        /// (spellcheck.rs `SpellCheckSetup`).
        pub(crate) setup: Value,
    }

    impl SpellCheckState {
        qproperty!("available", Member = available, Notify = available_changed);
        qproperty!("revision", Member = revision, Notify = revision_changed);
        qproperty!("setup", Member = setup, Notify = setup_changed);

        #[qsignal]
        pub fn available_changed(&mut self);
        #[qsignal]
        pub fn revision_changed(&mut self);
        #[qsignal]
        pub fn setup_changed(&mut self);

        /// A bridge over `service`.
        pub fn new(service: Rc<SpellCheckService>) -> Self {
            Self {
                available: service.available(),
                setup: setup_value(&service),
                service: Some(service),
                revision: 0,
            }
        }

        #[qslot]
        pub fn check(&self, text: String, language: String) -> String {
            self.service
                .as_ref()
                .map_or_else(|| "[]".to_owned(), |s| s.check_json(&text, &language))
        }

        #[qslot]
        pub fn suggestions(&self, word: String, language: String) -> Vec<String> {
            self.service
                .as_ref()
                .map(|s| s.suggestions(&word, &language))
                .unwrap_or_default()
        }

        #[qslot]
        pub fn learn(&mut self, word: String, language: String) {
            if self
                .service
                .as_ref()
                .is_some_and(|s| s.learn(&word, &language))
            {
                self.bump();
            }
        }

        #[qslot]
        pub fn ignore(&mut self, word: String, language: String) {
            if self
                .service
                .as_ref()
                .is_some_and(|s| s.ignore(&word, &language))
            {
                self.bump();
            }
        }

        /// Looks for the spell checker and its dictionaries again (Check
        /// again in Settings), so installed packages work without a restart.
        #[qslot]
        pub fn probe_again(&mut self) {
            let Some(service) = self.service.clone() else {
                return;
            };
            service.probe_again();
            let available = service.available();
            if available != self.available {
                self.available = available;
                self.available_changed();
            }
            self.setup = setup_value(&service);
            self.setup_changed();
            // Open fields check with the new dictionaries.
            self.bump();
        }

        /// Checks with the dictionaries stored in the settings (the driver
        /// calls this when they change).
        pub fn use_languages(&mut self, languages: Vec<String>) {
            let Some(service) = self.service.clone() else {
                return;
            };
            if service.set_languages(languages) {
                self.setup = setup_value(&service);
                self.setup_changed();
                self.bump();
            }
        }

        fn bump(&mut self) {
            self.revision = self.revision.wrapping_add(1);
            self.revision_changed();
        }
    }
}

fn setup_value(service: &SpellCheckService) -> Value {
    serde_json::to_value(service.setup()).unwrap_or(Value::Null)
}

pub use spellcheck_state::SpellCheckState;
