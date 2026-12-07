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

    Component {
        id: sectionComponent
        SpellCheckSettings { width: 600; spellCheck: bridge }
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
    }

    function test_missing_enchant_explains_and_offers_the_command() {
        bridge.setup = { state: "backendMissing", language: null, languages: [], localeLanguage: "de",
                         localeDictionaryMissing: false, distribution: "fedora",
                         installCommand: "sudo dnf install enchant2 hunspell-de" }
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
                         localeDictionaryMissing: false, distribution: "other", installCommand: null }
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-problem").text, L10n.t("settingsSpellCheckNoDictionaries"))
        verify(!shown(section, "settings-spell-check-command"))
        verify(shown(section, "settings-spell-check-again"))
    }

    function test_working_shows_the_dictionary_only() {
        bridge.setup = { state: "ready", language: "en_US", languages: ["en_US"], localeLanguage: "en",
                         localeDictionaryMissing: false, distribution: "arch", installCommand: null }
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-status").text, L10n.t("settingsSpellCheckWorking"))
        compare(find(section, "settings-spell-check-dictionary").text, "en_US")
        verify(!shown(section, "settings-spell-check-problem"))
        verify(!shown(section, "settings-spell-check-command"))
        verify(!shown(section, "settings-spell-check-again"))
    }

    function test_working_in_another_language_says_so() {
        bridge.setup = { state: "ready", language: "en_US", languages: ["en_US"], localeLanguage: "de",
                         localeDictionaryMissing: true, distribution: "arch",
                         installCommand: "sudo pacman -S --needed hunspell hunspell-de" }
        const section = createTemporaryObject(sectionComponent, settingsCase)
        compare(find(section, "settings-spell-check-status").text, L10n.t("settingsSpellCheckWorking"))
        compare(find(section, "settings-spell-check-problem").text,
                L10n.tn("settingsSpellCheckLocaleMissing", { language: "de" }))
        verify(shown(section, "settings-spell-check-command"))
        verify(shown(section, "settings-spell-check-again"))
    }
}
