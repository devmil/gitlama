pragma ComponentBehavior: Bound
import QtQuick
import Meridian

// Spell checking: whether it works, which languages messages are checked in
// (several at once, or Automatic for the system language), and when something
// is missing what to install or turn on for this platform, with Check again
// to use it without a restart.
MeridianSettingsGroup {
    id: group

    /// The SpellCheckState bridge (Store.spellCheck).
    property var spellCheck: Store.spellCheck
    /// The settings bridge that stores the chosen languages (Store.settings).
    property var settingsBridge: Store.settings
    readonly property var setup: spellCheck ? (spellCheck.setup ?? null) : null
    readonly property string setupState: setup ? (setup.state ?? "") : ""
    readonly property string platform: setup ? (setup.platform ?? "") : ""
    readonly property bool ready: setupState === "ready"
    readonly property string command: setup ? (setup.installCommand ?? "") : ""
    readonly property string localeLanguage: setup ? (setup.localeLanguage ?? "") : ""
    readonly property var installed: ready ? (setup.languages ?? []) : []
    readonly property var chosen: setup ? (setup.chosenLanguages ?? []) : []
    readonly property var missing: setup ? (setup.missingLanguages ?? []) : []
    /// The dictionaries messages are checked with now.
    readonly property var checkingWith: chosen.length > 0 ? chosen
        : (ready && (setup.language ?? "").length > 0 ? [setup.language] : [])
    /// Only Automatic asks for the locale's dictionary.
    readonly property bool localeMissing: ready && chosen.length === 0
        && setup.localeDictionaryMissing === true

    objectName: "settings-spell-check"
    title: L10n.t("settingsSpellCheck")

    function toggle(language, on) {
        if (!settingsBridge)
            return
        if (language === "")
            settingsBridge.resetSpellCheckLanguages()
        else
            settingsBridge.setSpellCheckLanguage(language, on)
    }

    MeridianText {
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: group.platform === "macos" ? L10n.t("settingsSpellCheckHintMacos")
            : group.platform === "windows" ? L10n.t("settingsSpellCheckHintWindows")
            : L10n.t("settingsSpellCheckHint")
    }
    MeridianSettingsRow {
        visible: group.setup !== null
        width: parent.width
        label: L10n.t("settingsSpellCheckStatus")
        MeridianText {
            objectName: "settings-spell-check-status"
            color: group.ready ? Theme.colors.ink : Theme.colors.danger
            text: L10n.t(group.ready ? "settingsSpellCheckWorking" : "settingsSpellCheckNotWorking")
        }
    }
    MeridianSettingsRow {
        visible: group.checkingWith.length > 0
        width: parent.width
        label: group.checkingWith.length > 1 ? L10n.t("settingsSpellCheckDictionaries")
            : L10n.t("settingsSpellCheckDictionary")
        MeridianText {
            objectName: "settings-spell-check-dictionary"
            text: group.checkingWith.join(", ")
        }
    }
    Column {
        objectName: "settings-spell-check-languages"
        visible: group.installed.length > 1 || group.chosen.length > 0
        width: parent.width
        spacing: Theme.space.s2
        MeridianText {
            width: parent.width
            role: MeridianText.Label
            text: L10n.t("settingsSpellCheckLanguages")
        }
        MeridianText {
            width: parent.width
            role: MeridianText.Caption
            color: Theme.colors.inkMuted
            wrapMode: Text.Wrap
            elide: Text.ElideNone
            text: L10n.t("settingsSpellCheckLanguagesHint")
        }
        Flow {
            width: parent.width
            spacing: Theme.space.s2
            MeridianChip {
                objectName: "settings-spell-check-language-automatic"
                interactive: true
                selected: group.chosen.length === 0
                text: L10n.t("settingsSpellCheckAutomatic")
                Accessible.role: Accessible.CheckBox
                Accessible.checkable: true
                Accessible.checked: selected
                onClicked: group.toggle("", false)
            }
            Repeater {
                model: group.installed
                delegate: MeridianChip {
                    required property string modelData
                    objectName: "settings-spell-check-language-" + modelData
                    interactive: true
                    selected: group.chosen.indexOf(modelData) >= 0
                    text: modelData
                    Accessible.role: Accessible.CheckBox
                    Accessible.checkable: true
                    Accessible.checked: selected
                    onClicked: group.toggle(modelData, !selected)
                }
            }
        }
    }
    MeridianText {
        objectName: "settings-spell-check-missing"
        visible: group.missing.length > 0
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: visible ? L10n.tn("settingsSpellCheckChosenMissing", { languages: group.missing.join(", ") }) : ""
    }
    MeridianText {
        objectName: "settings-spell-check-problem"
        visible: group.setup !== null && (!group.ready || group.localeMissing)
        width: parent.width
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        color: group.ready ? Theme.colors.ink : Theme.colors.danger
        text: group.ready ? L10n.tn("settingsSpellCheckLocaleMissing", { language: group.localeLanguage })
            : group.platform === "macos" ? L10n.t("settingsSpellCheckSetupMacos")
            : group.platform === "windows" ? L10n.t("settingsSpellCheckSetupWindows")
            : group.setupState === "backendMissing" ? L10n.t("settingsSpellCheckBackendMissing")
            : group.setupState === "noDictionaries" ? L10n.t("settingsSpellCheckNoDictionaries")
            : ""
        Accessible.role: group.ready ? Accessible.StaticText : Accessible.AlertMessage
        Accessible.name: text
    }
    MeridianText {
        visible: group.setup !== null && group.command.length > 0
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        text: L10n.t("settingsSpellCheckInstallWith")
    }
    Row {
        visible: group.setup !== null && group.command.length > 0
        width: parent.width
        spacing: Theme.space.s2
        MeridianTextField {
            id: commandField
            objectName: "settings-spell-check-command"
            width: parent.width - copyCommand.width - parent.spacing
            readOnly: true
            monospace: true
            text: group.command
            Accessible.name: L10n.t("settingsSpellCheckInstallWith")
        }
        MeridianButton {
            id: copyCommand
            variant: MeridianButton.Secondary
            text: L10n.t("settingsSpellCheckCopyCommand")
            onClicked: Store.actions.copyText(group.command, L10n.t("settingsSpellCheckCommandCopied"))
        }
    }
    MeridianText {
        visible: group.setup !== null && !group.ready && group.command.length === 0
            && group.platform === "linux"
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: L10n.t("settingsSpellCheckInstallGeneric")
    }
    MeridianText {
        objectName: "settings-spell-check-more"
        visible: group.ready
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: group.platform === "macos" ? L10n.t("settingsSpellCheckMoreMacos")
            : group.platform === "windows" ? L10n.t("settingsSpellCheckMoreWindows")
            : L10n.t("settingsSpellCheckMoreLinux")
    }
    MeridianButton {
        objectName: "settings-spell-check-again"
        visible: group.spellCheck !== null
        variant: MeridianButton.Secondary
        text: L10n.t("settingsSpellCheckAgain")
        onClicked: group.spellCheck.probeAgain()
    }
}
