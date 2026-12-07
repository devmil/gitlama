//! The settings dialog's writes:
//! automatic fetching, shortcuts, spell-check languages and the
//! per-repository reset. Appearance
//! writes go through the generic appearance patch.

use gitlama_contract::domain::path_identity::NativePathIdentity;
use gitlama_contract::storage::NativeAutoFetchSettings;

use crate::auto_fetch::set_auto_fetch_override;
use crate::commands;
use crate::settings::SettingsService;

/// The intervals the settings offer, in minutes.
pub const AUTO_FETCH_INTERVALS: [u32; 5] = [5, 10, 15, 30, 60];
/// The diff context choices, in lines.
pub const CONTEXT_CHOICES: [u32; 4] = [0, 3, 6, 10];

/// Why a settings write was refused: an l10n key for the dialog's footer.
pub fn failure_key(code: commands::ShortcutFailure) -> &'static str {
    match code {
        commands::ShortcutFailure::Reserved => "settingsShortcutReserved",
        commands::ShortcutFailure::Conflict => "settingsShortcutConflict",
        _ => "settingsShortcutInvalid",
    }
}

pub fn update_auto_fetch(settings: &SettingsService, auto_fetch: NativeAutoFetchSettings) -> bool {
    settings
        .update(|document| document.auto_fetch = auto_fetch)
        .is_ok()
}

/// Overrides automatic fetching for `repository`; None follows the
/// application.
pub fn set_repository_auto_fetch(
    settings: &SettingsService,
    repository: &NativePathIdentity,
    value: Option<bool>,
) -> bool {
    settings
        .update(|document| set_auto_fetch_override(document, repository, value))
        .is_ok()
}

/// Binds `command` to `input` (blank removes the binding) and saves at once;
/// Err is the l10n key of why not.
pub async fn set_shortcut(
    settings: &SettingsService,
    command: &str,
    input: &str,
    mac: bool,
) -> Result<(), &'static str> {
    let current = settings.with(|document| commands::without_retired(&document.shortcut_overrides));
    let overrides = commands::replace(&current, command, Some(input), mac)
        .map_err(|error| failure_key(error.code))?;
    settings
        .update_durable(
            move |document| document.shortcut_overrides = overrides,
            |current, previous| current.shortcut_overrides = previous.shortcut_overrides.clone(),
        )
        .await
        .map_err(|_| "settingsSaveFailed")
}

pub async fn reset_shortcuts(settings: &SettingsService) -> Result<(), &'static str> {
    settings
        .update_durable(
            |document| document.shortcut_overrides.clear(),
            |current, previous| current.shortcut_overrides = previous.shortcut_overrides.clone(),
        )
        .await
        .map_err(|_| "settingsSaveFailed")
}

/// Forgets what is stored for `repository`: its automatic-fetch override
/// and its workspace state.
pub async fn reset_repository(
    settings: &SettingsService,
    repository: &NativePathIdentity,
) -> Result<(), &'static str> {
    let target = repository.clone();
    settings
        .update_durable(
            move |document| {
                set_auto_fetch_override(document, &target, None);
                document
                    .worktrees
                    .retain(|worktree| worktree.identity != target);
            },
            |current, previous| {
                current.repository_options = previous.repository_options.clone();
                current.worktrees = previous.worktrees.clone();
            },
        )
        .await
        .map_err(|_| "settingsSaveFailed")
}

/// The most dictionaries a user can check with at once (the stored limit).
pub const MAX_SPELL_CHECK_LANGUAGES: usize = 32;

/// `current` with `language` added (`enabled`) or removed, in choice order;
/// None when nothing changes or the tag cannot be stored.
pub fn toggled_languages(current: &[String], language: &str, enabled: bool) -> Option<Vec<String>> {
    let valid =
        !language.is_empty() && language.len() <= 64 && !language.chars().any(char::is_control);
    let has = current.iter().any(|chosen| chosen == language);
    if enabled == has || (enabled && (!valid || current.len() >= MAX_SPELL_CHECK_LANGUAGES)) {
        return None;
    }
    let mut next = current.to_vec();
    if enabled {
        next.push(language.to_owned());
    } else {
        next.retain(|chosen| chosen != language);
    }
    Some(next)
}

/// Adds or removes `language` from the dictionaries messages are checked
/// with. Returns false when the write failed.
pub fn set_spell_check_language(settings: &SettingsService, language: &str, enabled: bool) -> bool {
    let current = settings.with(|document| document.spell_check_languages.clone());
    let Some(next) = toggled_languages(&current, language, enabled) else {
        return true;
    };
    settings
        .update(|document| document.spell_check_languages = next)
        .is_ok()
}

/// Checks with the system language again (Automatic).
pub fn reset_spell_check_languages(settings: &SettingsService) -> bool {
    if settings.with(|document| document.spell_check_languages.is_empty()) {
        return true;
    }
    settings
        .update(|document| document.spell_check_languages.clear())
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn toggling_languages_keeps_choice_order_and_limits() {
        let chosen = tags(&["en_US"]);
        assert_eq!(
            toggled_languages(&chosen, "de_DE", true),
            Some(tags(&["en_US", "de_DE"]))
        );
        assert_eq!(toggled_languages(&chosen, "en_US", true), None);
        assert_eq!(toggled_languages(&chosen, "en_US", false), Some(Vec::new()));
        assert_eq!(toggled_languages(&chosen, "fr_FR", false), None);
        assert_eq!(toggled_languages(&chosen, "", true), None);
        assert_eq!(toggled_languages(&chosen, "de\n", true), None);
        let full: Vec<String> = (0..MAX_SPELL_CHECK_LANGUAGES)
            .map(|i| format!("l{i}"))
            .collect();
        assert_eq!(toggled_languages(&full, "de_DE", true), None);
        // Removing still works at the limit.
        assert!(toggled_languages(&full, "l0", false).is_some());
    }
}
