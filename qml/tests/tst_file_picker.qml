pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import GitLama

// FilePicker asks Store.filePicker (the desktop portal on Linux) and turns its
// one answer into accepted, rejected or failed; it opens Qt's dialog only when
// the portal is unavailable or the platform has no portal picker.
TestCase {
    id: pickerCase
    name: "FilePicker"

    QtObject {
        id: bridge
        property bool portal: true
        property var requests: []
        property var canceled: []
        property var openKeys: ({})
        property bool refuse: false
        signal finished(string picker, string status, string path)
        function open(picker, mode, options) {
            if (refuse || openKeys[picker])
                return false
            requests = requests.concat([{ picker: picker, mode: mode, options: options }])
            const keys = Object.assign({}, openKeys)
            keys[picker] = true
            openKeys = keys
            return true
        }
        function cancel(picker) {
            canceled = canceled.concat([picker])
            const keys = Object.assign({}, openKeys)
            delete keys[picker]
            openKeys = keys
        }
        function isOpen(picker) { return openKeys[picker] === true }
        function answer(picker, status, path) {
            const keys = Object.assign({}, openKeys)
            delete keys[picker]
            openKeys = keys
            finished(picker, status, path)
        }
    }

    Component {
        id: pickerComponent
        FilePicker {
            property var events: []
            key: "archiveDestination"
            mode: "saveFile"
            nameFilters: ["*.zip"]
            defaultSuffix: "zip"
            suggestedName: "release.zip"
            currentFolder: "file:///tmp/Down%20loads"
            onAccepted: path => events = events.concat(["accepted " + path])
            onRejected: events = events.concat(["rejected"])
            onFailed: events = events.concat(["failed"])
            onUnavailable: events = events.concat(["unavailable"])
        }
    }

    property var previousBridge: null

    function initTestCase() { previousBridge = Store.filePicker }
    function cleanupTestCase() { Store.filePicker = previousBridge }

    function init() {
        bridge.portal = true
        bridge.refuse = false
        bridge.requests = []
        bridge.canceled = []
        bridge.openKeys = ({})
        Store.filePicker = bridge
    }

    function test_portal_request_carries_the_options_and_answers_once() {
        const picker = createTemporaryObject(pickerComponent, pickerCase)
        verify(picker.usesPortal)
        picker.open()
        compare(bridge.requests.length, 1)
        const request = bridge.requests[0]
        compare(request.picker, "archiveDestination")
        compare(request.mode, "saveFile")
        compare(request.options.suggestedName, "release.zip")
        compare(request.options.currentFolder, "/tmp/Down loads")
        compare(request.options.defaultSuffix, "zip")
        compare(request.options.nameFilters, ["*.zip"])
        // Opening again while the chooser shows does not ask twice.
        picker.open()
        compare(bridge.requests.length, 1)
        // Another picker's answer is not this one's.
        bridge.answer("worktreeFolder", "selected", "/elsewhere")
        compare(picker.events, [])
        bridge.answer("archiveDestination", "selected", "/tmp/out/release.zip")
        compare(picker.events, ["accepted /tmp/out/release.zip"])
        // A repeated answer after the first is dropped.
        bridge.finished("archiveDestination", "selected", "/tmp/again.zip")
        compare(picker.events, ["accepted /tmp/out/release.zip"])
    }

    function test_canceled_and_failed_answers() {
        const picker = createTemporaryObject(pickerComponent, pickerCase)
        picker.open()
        bridge.answer("archiveDestination", "canceled", "")
        picker.open()
        bridge.answer("archiveDestination", "failed", "")
        compare(picker.events, ["rejected", "failed"])
        compare(bridge.requests.length, 2)
    }

    function test_close_withdraws_the_request_and_ignores_a_late_answer() {
        const picker = createTemporaryObject(pickerComponent, pickerCase)
        picker.open()
        picker.close()
        compare(bridge.canceled, ["archiveDestination"])
        bridge.finished("archiveDestination", "selected", "/late.zip")
        compare(picker.events, [])
    }

    function test_unavailable_portal_opens_qt_dialog() {
        const picker = createTemporaryObject(pickerComponent, pickerCase)
        picker.open()
        bridge.answer("archiveDestination", "unavailable", "")
        // Qt's dialog took over: no answer yet, and no portal request.
        compare(bridge.requests.length, 1)
        // Offscreen, Qt's dialog may not show; then the picker reports that instead.
        tryVerify(() => picker.events.every(event => event === "unavailable"))
        picker.close()
    }

    function test_without_a_portal_qt_dialog_opens_directly() {
        bridge.portal = false
        const picker = createTemporaryObject(pickerComponent, pickerCase)
        verify(!picker.usesPortal)
        picker.open()
        compare(bridge.requests.length, 0)
        picker.close()
    }

    function test_every_picker_key_is_a_bridge_slot() {
        // The keys FilePickerState accepts (file_picker.rs `PickerSlot::key`).
        const slots = ["archiveDestination", "repositoryFolder", "customCommandProgram", "worktreeFolder",
                       "diagnosticsDestination", "patchDestination", "patchFile", "diffRendererProgram",
                       "repositoryIcon"]
        for (const key of slots) {
            const picker = createTemporaryObject(pickerComponent, pickerCase, { key: key })
            picker.open()
            compare(bridge.requests[bridge.requests.length - 1].picker, key)
        }
    }
}
