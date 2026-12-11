import QtQuick
import QtTest
import Meridian
import GitLama

// Recent commit messages in the commit editor: Up in an empty subject
// recalls them newest first, Down and Escape bring the draft back, editing
// keeps a recalled message, and only the current HEAD's messages are offered.
TestCase {
    id: historyCase
    name: "CommitMessageHistory"
    width: 600
    height: 400
    visible: true
    when: windowShown

    readonly property var recent: [
        { objectId: "c3", subject: "Third", description: "Body three" },
        { objectId: "c2", subject: "Second", description: "" },
        { objectId: "c2b", subject: "Second", description: "" },
        { objectId: "c1", subject: "First", description: "Body one" }
    ]

    // Stands in for the CommitState bridge; loads answer at once.
    QtObject {
        id: fakeCommit
        property var state: ({})
        property var draft: null
        property string head: "head1"
        property int loads: 0
        signal committed(bool push)
        signal fixupSuggested(var suggestion)
        function loadTools() {
            loads += 1
            state = { recent: historyCase.recent, toolsHead: head, toolsFailed: false }
        }
        function updateDraft(subject, description) {}
    }
    QtObject {
        id: fakeWorkspace
        property var tabs: []
        property var active: ({ headObjectId: "head1", branch: "main" })
    }

    Component {
        id: historyComponent
        CommitMessageHistory {}
    }
    Component {
        id: editorComponent
        CommitEditor { width: 600 }
    }

    function cleanup() {
        Store.commit = null
        Store.workspace = null
        fakeCommit.state = ({})
        fakeCommit.head = "head1"
        fakeWorkspace.active = ({ headObjectId: "head1", branch: "main" })
    }

    function test_history_steps_and_restores() {
        const history = createTemporaryObject(historyComponent, historyCase, { messages: historyCase.recent })
        const shown = []
        history.show.connect((subject, description) => shown.push(subject + "|" + description))
        compare(history.entries.length, 3, "repeats are dropped")
        verify(!history.older("typed", ""), "a typed subject keeps Up")
        verify(history.older("", "draft body"))
        compare(shown[shown.length - 1], "Third|Body three")
        verify(history.older("Third", "Body three"))
        verify(history.older("Second", ""))
        compare(shown[shown.length - 1], "First|Body one")
        verify(history.older("First", "Body one"), "the oldest keeps the key")
        compare(history.index, 2)
        verify(history.newer())
        compare(shown[shown.length - 1], "Second|")
        verify(history.restore())
        compare(shown[shown.length - 1], "|draft body", "Escape brings the draft back")
        verify(!history.browsing)
        verify(!history.newer(), "Down without browsing does nothing")
    }

    function test_new_history_ends_browsing() {
        const history = createTemporaryObject(historyComponent, historyCase, { messages: historyCase.recent })
        verify(history.older("", ""))
        history.messages = historyCase.recent.slice()
        verify(history.browsing, "the same messages again keep browsing")
        history.messages = [{ subject: "Other", description: "" }]
        verify(!history.browsing)
    }

    function test_up_in_the_editor_recalls_messages() {
        Store.workspace = fakeWorkspace
        Store.commit = fakeCommit
        const editor = createTemporaryObject(editorComponent, historyCase)
        verify(editor !== null)
        tryVerify(() => editor.recentMessages.length === 4, 2000, "recent messages load")
        const subject = editor.subject
        subject.forceActiveFocus()
        keyClick(Qt.Key_Up)
        compare(subject.text, "Third")
        keyClick(Qt.Key_Up)
        compare(subject.text, "Second")
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        compare(subject.text, "", "Down past the newest restores the empty draft")

        keyClick(Qt.Key_Up)
        compare(subject.text, "Third")
        keyClick("X")
        compare(subject.text, "ThirdX")
        keyClick(Qt.Key_Escape)
        compare(subject.text, "ThirdX", "an edited message is the draft")
        keyClick(Qt.Key_Up)
        compare(subject.text, "ThirdX", "Up in a typed subject does not replace it")
    }

    function test_other_head_offers_nothing() {
        Store.workspace = fakeWorkspace
        Store.commit = fakeCommit
        fakeCommit.head = "other"
        const editor = createTemporaryObject(editorComponent, historyCase)
        tryVerify(() => fakeCommit.loads > 0, 2000)
        compare(editor.recentMessages.length, 0, "another HEAD's messages are not offered")
        editor.subject.forceActiveFocus()
        keyClick(Qt.Key_Up)
        compare(editor.subject.text, "")
        const loads = fakeCommit.loads
        fakeCommit.head = "head2"
        fakeWorkspace.active = ({ headObjectId: "head2", branch: "main" })
        tryVerify(() => fakeCommit.loads > loads, 2000, "a new HEAD reloads")
        tryCompare(editor.recentMessages, "length", 4)
    }
}
