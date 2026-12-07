pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Meridian
import GitLama

// The Linux spell check settings say whether checking works, what to install
// when it does not, and look again on Check again.
TestCase {
    id: settingsCase
    name: "SpellCheckSettings"
    width: 640
    height: 600
    visible: true
    when: windowShown

    QtObject {
        id: bridge
        property bool available: false
        property int revision: 0
        property var setup: null
        property int probes: 0
        function probeAgain() { probes += 1 }
    }

    QtObject {
        id: settingsFake
        property var calls: []
        function setSpellCheckLanguage(language, enabled) { calls = calls.concat([language + " " + enabled]) }
        function resetSpellCheckLanguages() { calls = calls.concat(["reset"]) }
    }

    Component {
        id: sectionComponent
        SpellCheckSettings { width: 600; spellCheck: bridge; settingsBridge: settingsFake }
    }

    function find(item, name) {
        if (item.objectName === name)
            return item
        for (let i = 0; i < item.children.length; ++i) {
            const found = find(item.children[i], name)
            if (found)
                return found
        }
        return null
    }

    function shown(section, name) {
        const item = find(section, name)
        return item !== null && item.visible
    }

    function init() {
        bridge.probes = 0
        settingsFake.calls = []
    }

    function ready(fields) {
        const base = { state: "ready", language: "en_US", languages: ["en_US"], localeLanguage: "en",
                       localeDictionaryMissing: false, distribution: "arch", installCommand: null,
                       platform: "linux", chosenLanguages: [], missingLanguages: [] }
        return Object.assign(base, fields)
    }

    function test_missing_enchant_explains_and_offers_the_command() {
        bridge.setup = { state: "backendMissing", language: null, languages: [], localeLanguage: "de",
                         localeDictionaryMissing: false, distribution: "fedora",
                         installCommand: "sudo dnf install enchant2 hunspell-de", platform: "linux" }
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-status").text, L10n.t("settingsSpellCheckNotWorking"))
        compare(find(section, "settings-spell-check-problem").text, L10n.t("settingsSpellCheckBackendMissing"))
        verify(shown(section, "settings-spell-check-command"))
        compare(find(section, "settings-spell-check-command").text, "sudo dnf install enchant2 hunspell-de")
        verify(shown(section, "settings-spell-check-again"))
        mouseClick(find(section, "settings-spell-check-again"))
        compare(bridge.probes, 1)
    }

    function test_missing_dictionaries_on_an_unknown_distribution() {
        bridge.setup = { state: "noDictionaries", language: null, languages: [], localeLanguage: "en",
                         localeDictionaryMissing: false, distribution: "other", installCommand: null,
                         platform: "linux" }
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-problem").text, L10n.t("settingsSpellCheckNoDictionaries"))
        verify(!shown(section, "settings-spell-check-command"))
        verify(shown(section, "settings-spell-check-again"))
    }

    function test_working_shows_the_dictionary_only() {
        bridge.setup = ready({})
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-status").text, L10n.t("settingsSpellCheckWorking"))
        compare(find(section, "settings-spell-check-dictionary").text, "en_US")
        verify(!shown(section, "settings-spell-check-problem"))
        verify(!shown(section, "settings-spell-check-command"))
        // One dictionary: nothing to choose, but how to add more.
        verify(!shown(section, "settings-spell-check-languages"))
        compare(find(section, "settings-spell-check-more").text, L10n.t("settingsSpellCheckMoreLinux"))
        verify(shown(section, "settings-spell-check-again"))
    }

    function test_working_in_another_language_says_so() {
        bridge.setup = ready({ localeLanguage: "de", localeDictionaryMissing: true,
                               installCommand: "sudo pacman -S --needed hunspell hunspell-de" })
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-status").text, L10n.t("settingsSpellCheckWorking"))
        compare(find(section, "settings-spell-check-problem").text,
                L10n.tn("settingsSpellCheckLocaleMissing", { language: "de" }))
        verify(shown(section, "settings-spell-check-command"))
        verify(shown(section, "settings-spell-check-again"))
    }

    function test_choosing_languages_writes_the_settings() {
        bridge.setup = ready({ languages: ["de_DE", "en_US"] })
        const section = createTemporaryObject(sectionComponent, settingsCase)
        verify(shown(section, "settings-spell-check-languages"))
        verify(find(section, "settings-spell-check-language-automatic").selected)
        verify(!find(section, "settings-spell-check-language-de_DE").selected)
        find(section, "settings-spell-check-language-de_DE").clicked()
        compare(settingsFake.calls, ["de_DE true"])
    }

    function test_several_chosen_languages_check_together() {
        bridge.setup = ready({ languages: ["de_DE", "en_US"], chosenLanguages: ["en_US", "de_DE"],
                               localeLanguage: "fr", localeDictionaryMissing: true })
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-dictionary").text, "en_US, de_DE")
        verify(!find(section, "settings-spell-check-language-automatic").selected)
        verify(find(section, "settings-spell-check-language-de_DE").selected)
        // A deliberate choice does not ask for the locale's dictionary.
        verify(!shown(section, "settings-spell-check-problem"))
        find(section, "settings-spell-check-language-en_US").clicked()
        find(section, "settings-spell-check-language-automatic").clicked()
        compare(settingsFake.calls, ["en_US false", "reset"])
    }

    function test_an_uninstalled_choice_is_named() {
        bridge.setup = ready({ missingLanguages: ["fr_FR"] })
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-missing").text,
                L10n.tn("settingsSpellCheckChosenMissing", { languages: "fr_FR" }))
    }

    function test_windows_without_a_language_explains_windows_settings() {
        bridge.setup = { state: "backendMissing", language: null, languages: [], localeLanguage: "en",
                         localeDictionaryMissing: false, distribution: "other", installCommand: null,
                         platform: "windows", chosenLanguages: [], missingLanguages: [] }
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-problem").text, L10n.t("settingsSpellCheckSetupWindows"))
        verify(!shown(section, "settings-spell-check-command"))
        verify(shown(section, "settings-spell-check-again"))
    }

    function test_macos_names_its_own_settings_for_more_languages() {
        bridge.setup = ready({ platform: "macos", language: "en", languages: ["en"] })
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-more").text, L10n.t("settingsSpellCheckMoreMacos"))
    }
}
