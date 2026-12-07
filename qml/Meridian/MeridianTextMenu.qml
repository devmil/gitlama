pragma ComponentBehavior: Bound
import QtQuick

// The text editing menu of a field or selectable text (Flutter:
// MeridianTextMenuRequest with the native text menu builder): Cut, Copy,
// Paste and Select All, each only when it applies, in the platform's own
// menu. Put one inside a text control and set `target`; a secondary click
// opens it at the pointer, and `openAtCursor()` (the Menu key, Shift+F10)
// opens it at the cursor. It never takes focus, so the field keeps its
// selection. Labels come from `Theme.textMenuLabels` for localization.
Item {
    id: textMenu

    /// The TextInput or TextEdit (a T.TextField, T.TextArea or TextEdit).
    property Item target: parent
    /// The target seen dynamically: text controls share no common type.
    readonly property var field: target
    /// Read-only text offers Copy and Select All only.
    property bool readOnly: field ? field.readOnly === true : true
    /// Optional spell-check helper attached to the same field.
    property MeridianSpellCheck spellCheck: null
    readonly property bool opened: menu !== null && menu.opened
    /// The menu, built the first time it opens: most text never opens its
    /// menu, and a menu's surface holds a RectangularShadow, which Qt never
    /// frees (see MeridianShadow). Views that rebuild their rows, such as a
    /// Repeater over a new array, would otherwise leak one menu per row.
    property MeridianMenu menu: null

    /// The actions that apply now, in menu order.
    function actions() {
        const field = textMenu.field
        if (!field)
            return []
        const selected = field.selectedText.length > 0
        // A password field never copies or cuts.
        const secret = field.echoMode !== undefined && field.echoMode !== TextInput.Normal
        const result = []
        if (!textMenu.readOnly && selected && !secret)
            result.push("cut")
        if (selected && !secret)
            result.push("copy")
        if (!textMenu.readOnly && field.canPaste)
            result.push("paste")
        if (field.length > 0 && field.selectedText.length < field.length)
            result.push("selectAll")
        return result
    }

    function run(action) {
        const field = textMenu.field
        if (!field)
            return
        switch (action) {
        case "cut": field.cut(); break
        case "copy": field.copy(); break
        case "paste": field.paste(); break
        case "selectAll": field.selectAll(); break
        }
    }

    function _openWithMisspelling(x, y, misspelling) {
        const available = actions()
        if (available.length === 0 && !misspelling)
            return
        if (!menu)
            menu = menuComponent.createObject(textMenu)
        while (menu.count > 0)
            menu.takeItem(0).destroy()
        if (misspelling && spellCheck) {
            const suggestions = spellCheck.suggestionsFor(misspelling.word)
            for (const suggestion of suggestions) {
                const suggestionItem = suggestionComponent.createObject(null, {
                    text: suggestion,
                    misspellingEntry: misspelling,
                    replacementText: suggestion
                })
                menu.addItem(suggestionItem)
            }
            if (suggestions.length > 0)
                menu.addItem(separatorComponent.createObject(null))
            const addItem = spellActionComponent.createObject(null, {
                text: Theme.textMenuLabels.addToDictionary ?? "Add to Dictionary",
                spellAction: "learn",
                word: misspelling.word
            })
            menu.addItem(addItem)
            const ignoreItem = spellActionComponent.createObject(null, {
                text: Theme.textMenuLabels.ignoreSpelling ?? "Ignore",
                spellAction: "ignore",
                word: misspelling.word
            })
            menu.addItem(ignoreItem)
            if (available.length > 0)
                menu.addItem(separatorComponent.createObject(null))
        }
        for (const action of available) {
            const item = itemComponent.createObject(null, { editAction: action, text: Theme.textMenuLabels[action] ?? action })
            menu.addItem(item)
        }
        menu.popup(textMenu.target, x, y)
    }

    function open(x, y) {
        const misspelling = spellCheck && spellCheck.active ? spellCheck.misspellingAtPoint(x, y) : null
        _openWithMisspelling(x, y, misspelling)
    }

    /// Opens the menu at the cursor (keyboard invocation).
    function openAtCursor() {
        const field = textMenu.field
        if (!field)
            return
        const rectangle = field.cursorRectangle
        const misspelling = spellCheck && spellCheck.active ? spellCheck.misspellingAt(field.cursorPosition) : null
        _openWithMisspelling(rectangle.x, rectangle.y + rectangle.height, misspelling)
    }

    TapHandler {
        target: null
        parent: textMenu.target
        acceptedButtons: Qt.RightButton
        gesturePolicy: TapHandler.WithinBounds
        onTapped: eventPoint => textMenu.open(eventPoint.position.x, eventPoint.position.y)
    }

    Component {
        id: menuComponent
        MeridianMenu {
            nativeMenu: true
        }
    }

    Component {
        id: itemComponent
        MeridianMenuItem {
            required property string editAction
            onTriggered: textMenu.run(editAction)
        }
    }

    Component {
        id: suggestionComponent
        MeridianMenuItem {
            required property var misspellingEntry
            required property string replacementText
            onTriggered: if (textMenu.spellCheck) textMenu.spellCheck.replaceMisspelling(misspellingEntry, replacementText)
        }
    }

    Component {
        id: spellActionComponent
        MeridianMenuItem {
            required property string spellAction
            required property string word
            onTriggered: {
                if (!textMenu.spellCheck)
                    return
                if (spellAction === "learn")
                    textMenu.spellCheck.learn(word)
                else if (spellAction === "ignore")
                    textMenu.spellCheck.ignore(word)
            }
        }
    }

    Component {
        id: separatorComponent
        MeridianMenuSeparator {}
    }
}
