import QtQuick

// The commit editor's recent messages, stepped through like a shell's
// history: Up in an empty subject recalls the newest message, Up and Down
// move to older and newer ones, and Down past the newest or Escape brings
// back what the editor held before. Choosing a message from the menu starts
// at that message. Editing a recalled message keeps it as the draft.
QtObject {
    id: history

    /// Recent messages, newest first: [{subject, description}].
    property var messages: []
    /// The shown entry; -1 while the editor shows its own draft.
    property int index: -1
    readonly property bool browsing: index >= 0
    /// The messages without blank subjects and repeats, newest first.
    readonly property var entries: {
        const seen = new Set()
        const list = []
        for (const message of messages ?? []) {
            const subject = message.subject ?? ""
            const description = message.description ?? ""
            const key = subject + "\u0000" + description
            if (subject.trim().length === 0 || seen.has(key))
                continue
            seen.add(key)
            list.push({ subject: subject, description: description })
        }
        return list
    }

    /// Asks the editor to show this message.
    signal show(string subject, string description)

    property var _draft: null
    property string _entriesKey: ""
    // New history (another HEAD) ends browsing; the shown text stays.
    onEntriesChanged: {
        const key = JSON.stringify(entries)
        if (key !== _entriesKey) {
            _entriesKey = key
            edited()
        }
    }

    /// Shows entry `at`, remembering the editor's `subject` and
    /// `description` when browsing starts.
    function choose(at, subject, description) {
        if (at < 0 || at >= entries.length)
            return false
        if (index < 0)
            _draft = { subject: subject ?? "", description: description ?? "" }
        index = at
        show(entries[at].subject, entries[at].description)
        return true
    }
    /// Up: the next older message. Starts only from an empty subject; while
    /// browsing, the oldest message keeps the key.
    function older(subject, description) {
        if (index < 0)
            return (subject ?? "").length === 0 && choose(0, subject, description)
        choose(index + 1)
        return true
    }
    /// Down: the next newer message, then the draft.
    function newer() {
        if (index < 0)
            return false
        if (index === 0)
            return restore()
        return choose(index - 1)
    }
    /// Escape: back to what the editor held before browsing.
    function restore() {
        if (index < 0)
            return false
        const draft = _draft ?? { subject: "", description: "" }
        index = -1
        _draft = null
        show(draft.subject, draft.description)
        return true
    }
    /// The shown message was edited, committed or replaced: it is the draft.
    function edited() {
        index = -1
        _draft = null
    }
}
