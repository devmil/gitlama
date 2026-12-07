//! Projects the workbench spell checker to `MeridianSpellCheck` in QML.
//!
//! The service owns the native boundary; this object only forwards QML's
//! synchronous calls and bumps `revision` so open fields check again after a
//! word is learned or ignored.

use gitlama_workbench::spellcheck::SpellCheckService;
use qtbridge::qobject;
use std::rc::Rc;

#[qobject(ConvertToCamelCase)]
mod spellcheck_state {
    use super::*;

    #[derive(Default)]
    pub struct SpellCheckState {
        service: Option<Rc<SpellCheckService>>,
        pub(crate) available: bool,
        pub(crate) revision: i32,
    }

    impl SpellCheckState {
        qproperty!("available", Member = available);
        qproperty!("revision", Member = revision, Notify = revision_changed);

        #[qsignal]
        pub fn revision_changed(&mut self);

        /// A bridge over `service`. Availability does not change at runtime.
        pub fn new(service: Rc<SpellCheckService>) -> Self {
            Self {
                available: service.available(),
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

        fn bump(&mut self) {
            self.revision = self.revision.wrapping_add(1);
            self.revision_changed();
        }
    }
}

pub use spellcheck_state::SpellCheckState;
