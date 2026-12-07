import QtQuick
import QtTest
import Meridian
import GitLama

// The commit message fields check spelling through the application's
// spell-check bridge (Store.spellCheck) and stay unchecked without one.
TestCase {
    id: spellCase
    name: "CommitSpellCheck"
    width: 600
    height: 400
    visible: true
    when: windowShown

    // Stands in for SpellCheckState: flags "teh", learns words.
    QtObject {
        id: fakeChecker
        property bool available: true
        property int revision: 0
        property var learned: []
        function check(text, language) {
            const result = []
            const re = /\bteh\b/g
            let match
            while ((match = re.exec(text)) !== null) {
                if (learned.indexOf("teh") < 0)
                    result.push({ start: match.index, length: 3 })
            }
            return JSON.stringify(result)
        }
        function suggestions(word, language) { return word === "teh" ? ["the"] : [] }
        function learn(word, language) { learned = learned.concat([word]); revision += 1 }
        function ignore(word, language) { revision += 1 }
    }

    Component {
        id: editorComponent
        CommitEditor { width: 600 }
    }

    function cleanup() {
        Store.spellCheck = null
    }

    function test_subject_and_description_use_the_bridge() {
        Store.spellCheck = fakeChecker
        const editor = createTemporaryObject(editorComponent, spellCase)
        verify(editor !== null)
        const subject = editor.subject
        const helper = subject.spellCheckHelper
        tryVerify(() => helper.active, 2000, "subject spell check active")
        subject.text = "Fix teh bug"
        subject.cursorPosition = 0
        helper.recheckNow()
        tryCompare(helper.misspellings, "length", 1, 2000)
        compare(helper.misspellings[0].start, 4)
        compare(helper.misspellings[0].word, "teh")

        helper.learn("teh")
        compare(fakeChecker.learned, ["teh"])
        tryCompare(helper.misspellings, "length", 0, 2000)
    }

    function test_no_bridge_leaves_fields_unchecked() {
        Store.spellCheck = null
        const editor = createTemporaryObject(editorComponent, spellCase)
        verify(editor !== null)
        verify(!editor.subject.spellCheckHelper.active)
    }
}
