//! The platform spell checker behind GitLama's message fields.
//!
//! This service owns the native spell-check boundary (Enchant on Linux,
//! `NSSpellChecker` on macOS, `ISpellChecker` on Windows). It never fails: when
//! no backend or dictionary is installed it reports itself unavailable and
//! every call is a no-op. Checked text and words are never logged.
//!
//! [`SpellCheckService::setup`] tells the settings whether checking works and,
//! when it does not, what to install; [`SpellCheckService::probe_again`] looks
//! again after the user installed it, without a restart.
//!
//! The user may choose several dictionaries ([`SpellCheckService::set_languages`],
//! stored in the settings): a word is then flagged only when every chosen
//! language rejects it. With none chosen, the system language is used.

use meridian_spellcheck::{
    SpellCheckStatus, SpellChecker, check_in_languages, ignore_in_languages, learn_in_languages,
    misspellings_to_json, suggestions_in_languages,
};
use serde::Serialize;
use std::cell::RefCell;

type Probe = Box<dyn Fn() -> Box<dyn SpellChecker>>;

pub struct SpellCheckService {
    probe: Probe,
    environment: SetupEnvironment,
    checker: RefCell<Box<dyn SpellChecker>>,
    status: RefCell<SpellCheckStatus>,
    /// The dictionaries the user chose; empty follows the system language.
    chosen: RefCell<Vec<String>>,
}

/// The Linux distribution families GitLama knows install commands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Distribution {
    Fedora,
    Debian,
    Arch,
    Other,
}

/// What the setup help needs to know about this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupEnvironment {
    pub distribution: Distribution,
    /// The language of the user's locale (`de` for `de_DE.UTF-8`).
    pub locale_language: String,
}

impl SetupEnvironment {
    /// Reads `/etc/os-release` (Linux) and the locale variables.
    pub fn detect() -> Self {
        #[cfg(target_os = "linux")]
        let distribution = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .map_or(Distribution::Other, |text| distribution_of(&text));
        #[cfg(not(target_os = "linux"))]
        let distribution = Distribution::Other;
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty());
        Self {
            distribution,
            locale_language: locale_language(locale.as_deref()),
        }
    }
}

/// The distribution family named by an `os-release` file's `ID` and `ID_LIKE`.
pub fn distribution_of(os_release: &str) -> Distribution {
    let mut ids = Vec::new();
    for line in os_release.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key == "ID" || key == "ID_LIKE" {
            let value = value.trim().trim_matches(['"', '\'']);
            ids.extend(value.split_whitespace().map(str::to_ascii_lowercase));
        }
    }
    let has = |names: &[&str]| ids.iter().any(|id| names.contains(&id.as_str()));
    if has(&["fedora", "rhel", "centos"]) {
        Distribution::Fedora
    } else if has(&["debian", "ubuntu"]) {
        Distribution::Debian
    } else if has(&["arch", "archlinux"]) {
        Distribution::Arch
    } else {
        Distribution::Other
    }
}

/// The language of a locale value (`de_DE.UTF-8` → `de`); English for an
/// unset, `C` or `POSIX` locale.
pub fn locale_language(locale: Option<&str>) -> String {
    let base = locale
        .unwrap_or("")
        .split(['.', '@', '_', '-'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if base.is_empty()
        || base == "c"
        || base == "posix"
        || !base.chars().all(|c| c.is_ascii_alphabetic())
    {
        "en".to_owned()
    } else {
        base
    }
}

/// The settings' view of spell checking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckSetup {
    /// `ready`, `backendMissing` or `noDictionaries`.
    pub state: &'static str,
    /// The dictionary messages are checked with, when known.
    pub language: Option<String>,
    /// The installed dictionaries.
    pub languages: Vec<String>,
    /// The language of the user's locale.
    pub locale_language: String,
    /// Checking works, but no dictionary matches the locale's language.
    pub locale_dictionary_missing: bool,
    pub distribution: Distribution,
    /// A command that installs what is missing, when the distribution is known.
    pub install_command: Option<String>,
    /// `linux`, `macos`, `windows` or `other`, for the setup help.
    pub platform: &'static str,
    /// The chosen dictionaries that are installed; empty is Automatic.
    pub chosen_languages: Vec<String>,
    /// The chosen dictionaries that are no longer installed.
    pub missing_languages: Vec<String>,
}

/// This build's platform, as the setup help names it.
pub const PLATFORM: &str = if cfg!(target_os = "linux") {
    "linux"
} else if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "windows") {
    "windows"
} else {
    "other"
};

/// The Hunspell dictionary package for `language` on `distribution`.
fn dictionary_package(distribution: Distribution, language: &str) -> Option<String> {
    Some(match (distribution, language) {
        (Distribution::Fedora, _) => format!("hunspell-{language}"),
        (Distribution::Debian, "en") => "hunspell-en-us".to_owned(),
        (Distribution::Debian, "de") => "hunspell-de-de".to_owned(),
        (Distribution::Debian, _) => format!("hunspell-{language}"),
        (Distribution::Arch, "en") => "hunspell-en_us".to_owned(),
        (Distribution::Arch, "es") => "hunspell-es_es".to_owned(),
        (Distribution::Arch, _) => format!("hunspell-{language}"),
        (Distribution::Other, _) => return None,
    })
}

/// The command that installs Enchant (when `with_enchant`) and a dictionary.
pub fn install_command(
    distribution: Distribution,
    language: &str,
    with_enchant: bool,
) -> Option<String> {
    let dictionary = dictionary_package(distribution, language)?;
    let (installer, enchant) = match distribution {
        Distribution::Fedora => ("sudo dnf install", "enchant2"),
        Distribution::Debian => ("sudo apt install", "libenchant-2-2"),
        // Arch's enchant only optionally depends on hunspell, its provider.
        Distribution::Arch => ("sudo pacman -S --needed", "enchant hunspell"),
        Distribution::Other => return None,
    };
    Some(if with_enchant {
        format!("{installer} {enchant} {dictionary}")
    } else if distribution == Distribution::Arch {
        format!("{installer} hunspell {dictionary}")
    } else {
        format!("{installer} {dictionary}")
    })
}

impl SpellCheckService {
    /// A service over the checkers `probe` creates; the first is created now.
    pub fn new(probe: Probe, environment: SetupEnvironment) -> Self {
        let checker = probe();
        let status = checker.status();
        Self {
            probe,
            environment,
            checker: RefCell::new(checker),
            status: RefCell::new(status),
            chosen: RefCell::new(Vec::new()),
        }
    }

    /// Checks with `languages` from now on (empty: the system language).
    /// Returns whether the choice changed, so open fields check again.
    pub fn set_languages(&self, languages: Vec<String>) -> bool {
        if *self.chosen.borrow() == languages {
            return false;
        }
        *self.chosen.borrow_mut() = languages;
        true
    }

    fn installed(&self) -> Vec<String> {
        match &*self.status.borrow() {
            SpellCheckStatus::Ready { languages, .. } => languages.clone(),
            _ => Vec::new(),
        }
    }

    /// The chosen dictionaries that are installed, or `fallback` (the
    /// field's language, empty for the system default) when there are none.
    fn active(&self, fallback: &str) -> Vec<String> {
        let installed = self.installed();
        let active: Vec<String> = self
            .chosen
            .borrow()
            .iter()
            .filter(|language| installed.contains(language))
            .cloned()
            .collect();
        if active.is_empty() {
            vec![fallback.to_owned()]
        } else {
            active
        }
    }

    /// Whether a backend with at least one dictionary is installed.
    pub fn available(&self) -> bool {
        matches!(*self.status.borrow(), SpellCheckStatus::Ready { .. })
    }

    /// Creates the platform checker again, so packages installed since start
    /// are used. Returns whether availability changed.
    pub fn probe_again(&self) -> bool {
        let was = self.available();
        let checker = (self.probe)();
        *self.status.borrow_mut() = checker.status();
        *self.checker.borrow_mut() = checker;
        was != self.available()
    }

    /// Whether checking works and what to install when it does not.
    pub fn setup(&self) -> SpellCheckSetup {
        let env = &self.environment;
        let wanted = env.locale_language.as_str();
        let (state, language, languages) = match &*self.status.borrow() {
            SpellCheckStatus::Ready {
                language,
                languages,
            } => ("ready", language.clone(), languages.clone()),
            SpellCheckStatus::BackendMissing => ("backendMissing", None, Vec::new()),
            SpellCheckStatus::NoDictionaries => ("noDictionaries", None, Vec::new()),
        };
        let matches_locale = |tag: &String| {
            let base = tag.split(['_', '-']).next().unwrap_or("");
            base.eq_ignore_ascii_case(wanted)
        };
        let locale_dictionary_missing = state == "ready" && !languages.iter().any(matches_locale);
        let (chosen_installed, missing_languages): (Vec<String>, Vec<String>) = self
            .chosen
            .borrow()
            .iter()
            .cloned()
            .partition(|chosen| languages.contains(chosen));
        let install = match state {
            "backendMissing" => install_command(env.distribution, wanted, true),
            "noDictionaries" => install_command(env.distribution, wanted, false),
            _ if locale_dictionary_missing => install_command(env.distribution, wanted, false),
            _ => None,
        };
        SpellCheckSetup {
            state,
            language,
            languages,
            locale_language: wanted.to_owned(),
            locale_dictionary_missing,
            distribution: env.distribution,
            install_command: install,
            platform: PLATFORM,
            chosen_languages: chosen_installed,
            missing_languages,
        }
    }

    /// Misspelled ranges of `text` as the JSON array `MeridianSpellCheck`
    /// reads (`[{"start":0,"length":4}]`, UTF-16 offsets).
    pub fn check_json(&self, text: &str, language: &str) -> String {
        if !self.available() || text.is_empty() {
            return "[]".to_owned();
        }
        let active = self.active(language);
        let tags: Vec<&str> = active.iter().map(String::as_str).collect();
        misspellings_to_json(&check_in_languages(
            self.checker.borrow().as_ref(),
            text,
            &tags,
        ))
    }

    /// Replacement suggestions for `word`.
    pub fn suggestions(&self, word: &str, language: &str) -> Vec<String> {
        if !self.available() || word.is_empty() {
            return Vec::new();
        }
        let active = self.active(language);
        let tags: Vec<&str> = active.iter().map(String::as_str).collect();
        suggestions_in_languages(self.checker.borrow().as_ref(), word, &tags)
    }

    /// Adds `word` to the user's personal dictionary. Returns whether the
    /// checker was asked, so open fields know to check again.
    pub fn learn(&self, word: &str, language: &str) -> bool {
        if !self.available() || word.is_empty() {
            return false;
        }
        let active = self.active(language);
        let tags: Vec<&str> = active.iter().map(String::as_str).collect();
        learn_in_languages(self.checker.borrow().as_ref(), word, &tags);
        true
    }

    /// Ignores `word` for this session. Returns whether the checker was asked.
    pub fn ignore(&self, word: &str, language: &str) -> bool {
        if !self.available() || word.is_empty() {
            return false;
        }
        let active = self.active(language);
        let tags: Vec<&str> = active.iter().map(String::as_str).collect();
        ignore_in_languages(self.checker.borrow().as_ref(), word, &tags);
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
        languages: Vec<String>,
    }

    struct FakeChecker {
        status: SpellCheckStatus,
        calls: Arc<Mutex<Calls>>,
    }

    impl SpellChecker for FakeChecker {
        fn is_available(&self) -> bool {
            matches!(self.status, SpellCheckStatus::Ready { .. })
        }
        /// "teh" is wrong everywhere, "haus" outside German.
        fn check(&self, text: &str, language: &str) -> Vec<Misspelling> {
            let mut calls = self.calls.lock().unwrap();
            calls.checked += 1;
            calls.languages.push(language.to_owned());
            let mut wrong = vec!["teh"];
            if !language.starts_with("de") {
                wrong.push("haus");
            }
            let mut found: Vec<Misspelling> = wrong
                .into_iter()
                .filter_map(|word| {
                    text.find(word).map(|start| Misspelling {
                        start: text[..start].encode_utf16().count(),
                        length: word.len(),
                    })
                })
                .collect();
            found.sort_by_key(|range| range.start);
            found
        }
        fn suggestions(&self, word: &str, language: &str) -> Vec<String> {
            match (word, language) {
                ("teh", _) => vec!["the".to_owned()],
                ("hous", "de_DE") => vec!["Haus".to_owned()],
                ("hous", _) => vec!["house".to_owned()],
                _ => Vec::new(),
            }
        }
        fn learn(&self, word: &str, language: &str) {
            self.calls
                .lock()
                .unwrap()
                .learned
                .push(format!("{word} {language}").trim().to_owned());
        }
        fn ignore(&self, word: &str, language: &str) {
            self.calls
                .lock()
                .unwrap()
                .ignored
                .push(format!("{word} {language}").trim().to_owned());
        }
        fn languages(&self) -> Vec<String> {
            Vec::new()
        }
        fn status(&self) -> SpellCheckStatus {
            self.status.clone()
        }
    }

    fn ready(languages: &[&str]) -> SpellCheckStatus {
        SpellCheckStatus::Ready {
            language: languages.first().map(|l| (*l).to_owned()),
            languages: languages.iter().map(|l| (*l).to_owned()).collect(),
        }
    }

    fn env(distribution: Distribution, language: &str) -> SetupEnvironment {
        SetupEnvironment {
            distribution,
            locale_language: language.to_owned(),
        }
    }

    /// A service whose probe answers each status of `statuses` in turn,
    /// keeping the last one.
    fn service_with(
        statuses: Vec<SpellCheckStatus>,
        environment: SetupEnvironment,
    ) -> (SpellCheckService, Arc<Mutex<Calls>>) {
        let calls = Arc::new(Mutex::new(Calls::default()));
        let probe_calls = Arc::clone(&calls);
        let queue = RefCell::new(statuses);
        let probe: Probe = Box::new(move || {
            let mut queue = queue.borrow_mut();
            let status = if queue.len() > 1 {
                queue.remove(0)
            } else {
                queue[0].clone()
            };
            Box::new(FakeChecker {
                status,
                calls: Arc::clone(&probe_calls),
            })
        });
        (SpellCheckService::new(probe, environment), calls)
    }

    fn service(available: bool) -> (SpellCheckService, Arc<Mutex<Calls>>) {
        let status = if available {
            ready(&["en_US"])
        } else {
            SpellCheckStatus::BackendMissing
        };
        service_with(vec![status], env(Distribution::Fedora, "en"))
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
        assert_eq!(calls.learned, vec!["GitLama en_US".to_owned()]);
        assert_eq!(calls.ignored, vec!["rebased en_US".to_owned()]);
    }

    #[test]
    fn several_languages_flag_only_what_all_reject() {
        let (spell, calls) = service_with(
            vec![ready(&["de_DE", "en_US"])],
            env(Distribution::Arch, "en"),
        );
        // Automatic: the field's language only.
        assert_eq!(
            spell.check_json("teh haus", ""),
            r#"[{"start":0,"length":3},{"start":4,"length":4}]"#
        );
        assert!(spell.set_languages(vec!["en_US".into(), "de_DE".into()]));
        assert!(!spell.set_languages(vec!["en_US".into(), "de_DE".into()]));
        assert_eq!(
            spell.check_json("teh haus", ""),
            r#"[{"start":0,"length":3}]"#
        );
        assert_eq!(
            spell.suggestions("hous", ""),
            vec!["house".to_owned(), "Haus".to_owned()]
        );
        assert!(spell.learn("GitLama", ""));
        let setup = spell.setup();
        assert_eq!(setup.chosen_languages, vec!["en_US", "de_DE"]);
        assert!(setup.missing_languages.is_empty());
        let calls = calls.lock().unwrap();
        assert_eq!(calls.learned, vec!["GitLama en_US", "GitLama de_DE"]);
        assert!(calls.languages.contains(&"de_DE".to_owned()));
    }

    #[test]
    fn a_chosen_dictionary_that_was_removed_falls_back() {
        let (spell, _) = service_with(vec![ready(&["en_US"])], env(Distribution::Arch, "en"));
        spell.set_languages(vec!["de_DE".into()]);
        // Only de_DE was chosen and it is gone: the system default checks.
        assert_eq!(spell.check_json("haus", ""), r#"[{"start":0,"length":4}]"#);
        let setup = spell.setup();
        assert!(setup.chosen_languages.is_empty());
        assert_eq!(setup.missing_languages, vec!["de_DE"]);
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

    #[test]
    fn missing_enchant_names_enchant_and_the_locale_dictionary() {
        let (spell, _) = service_with(
            vec![SpellCheckStatus::BackendMissing],
            env(Distribution::Fedora, "de"),
        );
        let setup = spell.setup();
        assert_eq!(setup.state, "backendMissing");
        assert_eq!(
            setup.install_command.as_deref(),
            Some("sudo dnf install enchant2 hunspell-de")
        );
    }

    #[test]
    fn missing_dictionaries_name_only_the_dictionary() {
        let (spell, _) = service_with(
            vec![SpellCheckStatus::NoDictionaries],
            env(Distribution::Debian, "en"),
        );
        let setup = spell.setup();
        assert_eq!(setup.state, "noDictionaries");
        assert_eq!(
            setup.install_command.as_deref(),
            Some("sudo apt install hunspell-en-us")
        );
    }

    #[test]
    fn a_dictionary_in_another_language_still_works_but_says_so() {
        let (spell, _) = service_with(vec![ready(&["en_US"])], env(Distribution::Arch, "de"));
        let setup = spell.setup();
        assert_eq!(setup.state, "ready");
        assert!(setup.locale_dictionary_missing);
        assert_eq!(setup.language.as_deref(), Some("en_US"));
        assert_eq!(
            setup.install_command.as_deref(),
            Some("sudo pacman -S --needed hunspell hunspell-de")
        );

        let (spell, _) = service_with(
            vec![ready(&["de_DE", "en_US"])],
            env(Distribution::Arch, "de"),
        );
        let setup = spell.setup();
        assert!(!setup.locale_dictionary_missing);
        assert_eq!(setup.install_command, None);
    }

    #[test]
    fn an_unknown_distribution_has_no_command() {
        let (spell, _) = service_with(
            vec![SpellCheckStatus::BackendMissing],
            env(Distribution::Other, "en"),
        );
        assert_eq!(spell.setup().install_command, None);
    }

    #[test]
    fn probing_again_picks_up_installed_packages() {
        let (spell, _) = service_with(
            vec![SpellCheckStatus::NoDictionaries, ready(&["en_US"])],
            env(Distribution::Fedora, "en"),
        );
        assert!(!spell.available());
        assert_eq!(spell.check_json("teh", ""), "[]");
        assert!(spell.probe_again());
        assert!(spell.available());
        assert_eq!(spell.check_json("teh", ""), r#"[{"start":0,"length":3}]"#);
        assert!(!spell.probe_again());
    }

    #[test]
    fn os_release_families() {
        assert_eq!(
            distribution_of("NAME=\"Fedora Linux\"\nID=fedora\n"),
            Distribution::Fedora
        );
        assert_eq!(
            distribution_of("ID=ubuntu\nID_LIKE=debian\n"),
            Distribution::Debian
        );
        assert_eq!(
            distribution_of("ID=\"linuxmint\"\nID_LIKE=\"ubuntu debian\"\n"),
            Distribution::Debian
        );
        assert_eq!(distribution_of("ID=arch\n"), Distribution::Arch);
        assert_eq!(
            distribution_of("ID=endeavouros\nID_LIKE=arch\n"),
            Distribution::Arch
        );
        assert_eq!(
            distribution_of("ID=opensuse-tumbleweed\nID_LIKE=\"opensuse suse\"\n"),
            Distribution::Other
        );
        assert_eq!(distribution_of(""), Distribution::Other);
    }

    #[test]
    fn locale_languages() {
        assert_eq!(locale_language(Some("de_DE.UTF-8")), "de");
        assert_eq!(locale_language(Some("en_GB")), "en");
        assert_eq!(locale_language(Some("sr_RS@latin")), "sr");
        assert_eq!(locale_language(Some("C.UTF-8")), "en");
        assert_eq!(locale_language(Some("POSIX")), "en");
        assert_eq!(locale_language(None), "en");
        // Nothing but letters reaches an install command.
        assert_eq!(locale_language(Some("x;rm")), "en");
    }
}
