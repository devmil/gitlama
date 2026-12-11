import QtQuick

// Read-only text a person can select and copy (Flutter:
// MeridianSelectableText): wraps, keeps the role's font and line height.
// It takes every MeridianText role, so content shown as a heading (a commit
// subject, a document title) can be copied in its own type.
TextEdit {
    id: root

    property int role: MeridianText.Body
    property bool tabular: false
    property bool selectable: true
    readonly property real firstLineHeight: roleLineHeight

    readonly property font roleFont: {
        const t = Theme.type
        switch (role) {
        case MeridianText.Display: return t.display
        case MeridianText.Title: return t.title
        case MeridianText.Heading: return t.heading
        case MeridianText.BodyStrong: return t.bodyStrong
        case MeridianText.Label: return t.label
        case MeridianText.Caption: return t.caption
        case MeridianText.Overline: return t.overline
        case MeridianText.Code: return t.code
        case MeridianText.CodeSm: return t.codeSm
        case MeridianText.Reading: return t.reading
        default: return t.body
        }
    }
    readonly property real roleLineHeight: {
        const t = Theme.type
        switch (role) {
        case MeridianText.Display: return t.displayLineHeight
        case MeridianText.Title: return t.titleLineHeight
        case MeridianText.Heading: return t.headingLineHeight
        case MeridianText.BodyStrong: return t.bodyStrongLineHeight
        case MeridianText.Label: return t.labelLineHeight
        case MeridianText.Caption: return t.captionLineHeight
        case MeridianText.Overline: return t.overlineLineHeight
        case MeridianText.Code: return t.codeLineHeight
        case MeridianText.CodeSm: return t.codeSmLineHeight
        case MeridianText.Reading: return t.readingLineHeight
        default: return t.bodyLineHeight
        }
    }

    font: tabular ? Qt.font({ family: roleFont.family, pixelSize: roleFont.pixelSize, weight: roleFont.weight,
                              letterSpacing: roleFont.letterSpacing, capitalization: roleFont.capitalization, features: { "tnum": 1 } })
                  : roleFont
    color: Theme.colors.ink
    selectionColor: Theme.colors.accentSoft
    selectedTextColor: Theme.colors.ink
    readOnly: true
    selectByMouse: selectable
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
            textMenu.openAtCursor()
            event.accepted = true
        }
    }
    activeFocusOnPress: selectable
    activeFocusOnTab: false
    wrapMode: TextEdit.Wrap
    textFormat: TextEdit.PlainText
    persistentSelection: false
    // Line boxes on the token grid.
    topPadding: Math.max(0, (roleLineHeight - fontMetrics.height) / 2)
    bottomPadding: topPadding
    onActiveFocusChanged: if (!activeFocus) deselect()

    FontMetrics {
        id: fontMetrics
        font: root.font
    }

    MeridianTextMenu {
        id: textMenu
        enabled: root.selectable
    }
}
