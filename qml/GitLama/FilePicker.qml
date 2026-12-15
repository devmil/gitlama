pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Dialogs

// A file or folder picker. On Linux it asks the desktop portal through
// Store.filePicker, so the person gets their desktop's own chooser whatever Qt
// platform theme the session sets. On macOS and Windows, and on Linux only when
// no portal answers, Qt's dialog opens (native on macOS and Windows).
Item {
    id: picker

    /// The picker's name in FilePickerState (one request at a time per name).
    required property string key
    /// "openFile", "saveFile" or "openFolder".
    property string mode: "openFile"
    /// The chooser's title; empty for the platform's own.
    property string title: ""
    /// Qt name filters, such as "*.zip" or "Text (*.txt)".
    property var nameFilters: []
    /// Appended to a saved file name without an extension.
    property string defaultSuffix: ""
    /// The folder the picker starts in (a file URL); empty for the platform's choice.
    property url currentFolder
    /// The file name a save picker suggests.
    property string suggestedName: ""
    /// The modality of Qt's dialog.
    property int modality: Qt.WindowModal

    /// The person chose `path`, a local path.
    signal accepted(string path)
    /// The person closed the picker without choosing.
    signal rejected()
    /// No picker could open: neither the portal nor Qt's dialog.
    signal unavailable()
    /// The portal ended the request without an answer.
    signal failed()

    readonly property bool usesPortal: Store.filePicker !== null && Store.filePicker !== undefined
                                       && Store.filePicker.portal === true
    /// Qt's dialog, once the fallback loaded it.
    readonly property var _dialog: fallback.item
    /// Whether this picker waits for an answer it started.
    property bool _waiting: false

    visible: false
    width: 0
    height: 0

    function open() {
        if (usesPortal) {
            if (_waiting && Store.filePicker.isOpen(key))
                return
            _waiting = Store.filePicker.open(key, mode, {
                title: title,
                suggestedName: suggestedName,
                currentFolder: localPath(currentFolder),
                nameFilters: nameFilters,
                defaultSuffix: defaultSuffix
            })
            if (_waiting)
                return
        }
        _openDialog()
    }

    /// Withdraws an open request without an answer.
    function close() {
        if (_waiting && usesPortal)
            Store.filePicker.cancel(key)
        _waiting = false
        if (_dialog)
            _dialog.close()
    }

    /// The local path of a file URL; other text is returned unchanged.
    function localPath(url) {
        const text = url ? url.toString() : ""
        return text.startsWith("file://") ? decodeURIComponent(text.slice(Qt.platform.os === "windows" ? 8 : 7)) : text
    }

    function _openDialog() {
        fallback.active = true
        const dialog = picker._dialog
        if (!dialog) {
            picker.unavailable()
            return
        }
        dialog.answered = false
        if (title.length > 0)
            dialog.title = title
        if (currentFolder.toString().length > 0)
            dialog.currentFolder = currentFolder
        if (mode === "saveFile" && suggestedName.length > 0)
            dialog.selectedFile = dialog.currentFolder.toString() + "/" + suggestedName
        dialog.open()
        // Without a platform picker and without Qt's own (a missing module),
        // open() shows nothing: report it instead of waiting forever.
        Qt.callLater(() => {
            if (picker._dialog === dialog && !dialog.visible && !dialog.answered)
                picker.unavailable()
        })
    }

    Connections {
        target: picker.usesPortal ? Store.filePicker : null
        function onFinished(name, status, path) {
            if (name !== picker.key || !picker._waiting)
                return
            picker._waiting = false
            if (status === "selected")
                picker.accepted(path)
            else if (status === "canceled")
                picker.rejected()
            else if (status === "unavailable")
                picker._openDialog()
            else
                picker.failed()
        }
    }

    Loader {
        id: fallback
        active: false
        sourceComponent: picker.mode === "openFolder" ? folderDialog : fileDialog
    }

    Component {
        id: fileDialog
        FileDialog {
            property bool answered: false
            fileMode: picker.mode === "saveFile" ? FileDialog.SaveFile : FileDialog.OpenFile
            nameFilters: picker.nameFilters
            defaultSuffix: picker.defaultSuffix
            modality: picker.modality
            onAccepted: {
                answered = true
                picker.accepted(picker.localPath(selectedFile))
            }
            onRejected: {
                answered = true
                picker.rejected()
            }
        }
    }

    Component {
        id: folderDialog
        FolderDialog {
            property bool answered: false
            modality: picker.modality
            onAccepted: {
                answered = true
                picker.accepted(picker.localPath(selectedFolder))
            }
            onRejected: {
                answered = true
                picker.rejected()
            }
        }
    }
}
