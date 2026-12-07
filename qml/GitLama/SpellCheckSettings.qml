pragma ComponentBehavior: Bound
import QtQuick
import Meridian

// Spell checking on Linux: whether Enchant and a dictionary are installed,
// which dictionary messages are checked with, and when something is missing
// what to install, with Check again to use it without a restart.
MeridianSettingsGroup {
    id: group

    /// The SpellCheckState bridge (Store.spellCheck).
    property var spellCheck: Store.spellCheck
    readonly property var setup: spellCheck ? (spellCheck.setup ?? null) : null
    readonly property string setupState: setup ? (setup.state ?? "") : ""
    readonly property bool ready: setupState === "ready"
    readonly property string command: setup ? (setup.installCommand ?? "") : ""
    readonly property string localeLanguage: setup ? (setup.localeLanguage ?? "") : ""

    objectName: "settings-spell-check"
    title: L10n.t("settingsSpellCheck")

    MeridianText {
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: L10n.t("settingsSpellCheckHint")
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
        visible: group.ready && (group.setup.language ?? "").length > 0
        width: parent.width
        label: L10n.t("settingsSpellCheckDictionary")
        MeridianText {
            objectName: "settings-spell-check-dictionary"
            text: group.ready ? (group.setup.language ?? "") : ""
        }
    }
    MeridianText {
        visible: group.ready && (group.setup.languages ?? []).length > 1
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: visible ? L10n.tn("settingsSpellCheckInstalled", { languages: group.setup.languages.join(", ") }) : ""
    }
    MeridianText {
        objectName: "settings-spell-check-problem"
        visible: group.setup !== null && (!group.ready || group.setup.localeDictionaryMissing === true)
        width: parent.width
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        color: group.ready ? Theme.colors.ink : Theme.colors.danger
        text: group.setupState === "backendMissing" ? L10n.t("settingsSpellCheckBackendMissing")
            : group.setupState === "noDictionaries" ? L10n.t("settingsSpellCheckNoDictionaries")
            : group.ready ? L10n.tn("settingsSpellCheckLocaleMissing", { language: group.localeLanguage })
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
        width: parent.width
        role: MeridianText.Caption
        color: Theme.colors.inkMuted
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: L10n.t("settingsSpellCheckInstallGeneric")
    }
    MeridianButton {
        objectName: "settings-spell-check-again"
        visible: group.spellCheck !== null && (!group.ready || group.setup.localeDictionaryMissing === true)
        variant: MeridianButton.Secondary
        text: L10n.t("settingsSpellCheckAgain")
        onClicked: group.spellCheck.probeAgain()
    }
}
