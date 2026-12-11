pragma ComponentBehavior: Bound
import QtQuick

// Holds a region while blocking work runs (Flutter: MeridianBusyOverlay).
// Fill the region with it: it takes pointer, wheel and keyboard input at
// once, but shows only after `motion-spinner-delay`, fading in over
// `motion-quick`, so fast work never flashes it (MM-68). A `scrim` at the
// busy-scrim share keeps the page readable; a raised card centres a
// spinner, the `message` (wrapping up to three lines within
// `busyOverlayMaxWidth`), an optional muted `detail` line and one `action`
// (usually Cancel).
FocusScope {
    id: root

    /// What is happening ("Verifying…"), announced when it appears.
    property string message
    /// A quieter second line under the message: the operation's subject or
    /// how long it has run ("Running for 12 seconds").
    property string detail
    /// The one thing the user can still do, such as cancelling.
    default property alias action: actionSlot.data

    /// A hidden action (Cancel when the work cannot stop) takes no room.
    readonly property bool hasAction: actionSlot.visibleChildren.length > 0

    Accessible.role: Accessible.AlertMessage
    Accessible.name: message

    // Input stops at once, before anything shows.
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        preventStealing: true
        onWheel: wheel => wheel.accepted = true
    }
    Keys.onPressed: event => event.accepted = true

    Item {
        id: shown
        objectName: "busyOverlayContent"
        anchors.fill: parent
        opacity: 0

        Rectangle {
            anchors.fill: parent
            color: Theme.colors.scrim
            opacity: Metrics.opacityBusyScrim
        }
        MeridianShadow {
            anchors.fill: card
            layers: Theme.shadows.float
            radius: card.radius
        }
        Rectangle {
            id: card
            anchors.centerIn: parent
            readonly property real actionGap: root.hasAction ? Theme.space.s4 : 0
            readonly property real leftPad: Theme.space.s6
            readonly property real rightPad: root.hasAction ? Theme.space.s4 : Theme.space.s6
            readonly property real vPad: Theme.space.s5
            // The text column's room: the card's widest less padding,
            // spinner and action; a longer message wraps.
            readonly property real widest: Math.min(Metrics.busyOverlayMaxWidth, parent.width - 2 * Theme.space.s5)
            readonly property real textRoom: Math.max(0, widest - leftPad - rightPad - Theme.size.icon - Theme.space.s4
                                                         - actionGap - actionSlot.width)
            width: Math.min(row.implicitWidth + actionGap + actionSlot.width + leftPad + rightPad, widest)
            height: Math.max(row.implicitHeight, actionSlot.height) + 2 * vPad
            radius: Theme.radius.xl
            color: Theme.colors.raised
            Row {
                id: row
                x: card.leftPad
                anchors.verticalCenter: parent.verticalCenter
                spacing: Theme.space.s4
                MeridianSpinner {
                    anchors.verticalCenter: parent.verticalCenter
                    size: Theme.size.icon
                    color: Theme.colors.accent
                    immediate: true
                }
                Column {
                    id: texts
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Theme.space.s1
                    width: Math.min(Math.max(messageText.implicitWidth, detailText.implicitWidth), card.textRoom)
                    MeridianText {
                        id: messageText
                        objectName: "busyOverlayMessage"
                        visible: root.message.length > 0
                        width: parent.width
                        role: MeridianText.BodyStrong
                        wrapMode: Text.Wrap
                        maximumLineCount: 3
                        text: root.message
                    }
                    MeridianText {
                        id: detailText
                        objectName: "busyOverlayDetail"
                        visible: root.detail.length > 0
                        width: parent.width
                        role: MeridianText.Caption
                        color: Theme.colors.inkMuted
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        text: root.detail
                    }
                }
            }
            // Beside the row, not in it: a hidden action leaves no gap.
            Item {
                id: actionSlot
                x: row.x + row.width + card.actionGap
                anchors.verticalCenter: parent.verticalCenter
                width: root.hasAction ? childrenRect.width : 0
                height: root.hasAction ? childrenRect.height : 0
            }
        }

        SequentialAnimation on opacity {
            running: true
            PauseAnimation { duration: Motion.spinnerDelay }
            NumberAnimation { to: 1; duration: Motion.quick; easing.type: Easing.OutCubic }
        }
    }
}
