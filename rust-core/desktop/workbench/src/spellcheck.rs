//! The platform spell checker behind GitLama's message fields.
//!
//! This service owns the native spell-check boundary (Enchant on Linux,
//! `NSSpellChecker` on macOS, `ISpellChecker` on Windows). It never fails: when
//! no backend or dictionary is installed it reports itself unavailable and
//! every call is a no-op. Checked text and words are never logged.

use meridian_spellcheck::{SpellChecker, misspellings_to_json};

pub struct SpellCheckService {
    checker: Box<dyn SpellChecker>,
    available: bool,
}

impl SpellCheckService {
    /// A service over `checker`; availability is read once.
    pub fn new(checker: Box<dyn SpellChecker>) -> Self {
        let available = checker.is_available();
        Self { checker, available }
    }

    /// Whether a backend with at least one dictionary is installed.
    pub fn available(&self) -> bool {
        self.available
    }

    /// Misspelled ranges of `text` as the JSON array `MeridianSpellCheck`
    /// reads (`[{"start":0,"length":4}]`, UTF-16 offsets).
    pub fn check_json(&self, text: &str, language: &str) -> String {
        if !self.available || text.is_empty() {
            return "[]".to_owned();
        }
        misspellings_to_json(&self.checker.check(text, language))
    }

    /// Replacement suggestions for `word`.
    pub fn suggestions(&self, word: &str, language: &str) -> Vec<String> {
        if !self.available || word.is_empty() {
            return Vec::new();
        }
        self.checker.suggestions(word, language)
    }

    /// Adds `word` to the user's personal dictionary. Returns whether the
    /// checker was asked, so open fields know to check again.
    pub fn learn(&self, word: &str, language: &str) -> bool {
        if !self.available || word.is_empty() {
            return false;
        }
        self.checker.learn(word, language);
        true
    }

    /// Ignores `word` for this session. Returns whether the checker was asked.
    pub fn ignore(&self, word: &str, language: &str) -> bool {
        if !self.available || word.is_empty() {
            return false;
        }
        self.checker.ignore(word, language);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meridian_spellcheck::Misspelling;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Calls {
        learned: Vec<String>,
        ignored: Vec<String>,
        checked: usize,
    }

    struct FakeChecker {
        available: bool,
        calls: Arc<Mutex<Calls>>,
    }

    impl SpellChecker for FakeChecker {
        fn is_available(&self) -> bool {
            self.available
        }
        fn check(&self, text: &str, _language: &str) -> Vec<Misspelling> {
            self.calls.lock().unwrap().checked += 1;
            text.find("teh")
                .map(|start| {
                    vec![Misspelling {
                        start: text[..start].encode_utf16().count(),
                        length: 3,
                    }]
                })
                .unwrap_or_default()
        }
        fn suggestions(&self, word: &str, _language: &str) -> Vec<String> {
            if word == "teh" {
                vec!["the".to_owned()]
            } else {
                Vec::new()
            }
        }
        fn learn(&self, word: &str, _language: &str) {
            self.calls.lock().unwrap().learned.push(word.to_owned());
        }
        fn ignore(&self, word: &str, _language: &str) {
            self.calls.lock().unwrap().ignored.push(word.to_owned());
        }
        fn languages(&self) -> Vec<String> {
            vec!["en_US".to_owned()]
        }
    }

    fn service(available: bool) -> (SpellCheckService, Arc<Mutex<Calls>>) {
        let calls = Arc::new(Mutex::new(Calls::default()));
        let checker = FakeChecker {
            available,
            calls: Arc::clone(&calls),
        };
        (SpellCheckService::new(Box::new(checker)), calls)
    }

    #[test]
    fn reports_utf16_ranges_as_json() {
        let (spell, _) = service(true);
        assert!(spell.available());
        assert_eq!(
            spell.check_json("Fix teh bug", ""),
            r#"[{"start":4,"length":3}]"#
        );
        // Offsets count UTF-16 code units, as QML text positions do.
        assert_eq!(
            spell.check_json("🦙 teh", ""),
            r#"[{"start":3,"length":3}]"#
        );
        assert_eq!(spell.check_json("Fix the bug", ""), "[]");
        assert_eq!(spell.suggestions("teh", ""), vec!["the".to_owned()]);
    }

    #[test]
    fn learn_and_ignore_reach_the_checker() {
        let (spell, calls) = service(true);
        assert!(spell.learn("GitLama", "en_US"));
        assert!(spell.ignore("rebased", "en_US"));
        assert!(!spell.learn("", "en_US"));
        let calls = calls.lock().unwrap();
        assert_eq!(calls.learned, vec!["GitLama".to_owned()]);
        assert_eq!(calls.ignored, vec!["rebased".to_owned()]);
    }

    #[test]
    fn an_unavailable_checker_is_never_asked() {
        let (spell, calls) = service(false);
        assert!(!spell.available());
        assert_eq!(spell.check_json("teh", ""), "[]");
        assert!(spell.suggestions("teh", "").is_empty());
        assert!(!spell.learn("teh", ""));
        assert!(!spell.ignore("teh", ""));
        let calls = calls.lock().unwrap();
        assert_eq!(calls.checked, 0);
        assert!(calls.learned.is_empty() && calls.ignored.is_empty());
    }
}
