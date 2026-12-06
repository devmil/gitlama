import QtQuick
import QtQuick.Templates as T

// Floating content that needs a field, check boxes or its own layout, opened
// from a trigger (Flutter: MeridianPopover). One task; bigger work is a
// Dialog. Escape and a click outside close it. Position it with x/y relative
// to its parent: below the trigger by default, above it when the window has
// no room below (a trigger in a bottom toolbar), and always kept inside the
// window.
T.Popup {
    id: control

    property real maxHeight: Metrics.popoverMaxHeight
    /// Opens above the trigger; decided each time it opens.
    property bool above: false
    readonly property real gap: Theme.space.s2

    width: Metrics.popoverWidth
    implicitHeight: Math.min(maxHeight, implicitContentHeight + topPadding + bottomPadding)
    padding: Theme.space.s6
    focus: true
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutsideParent
    // Keeps the popover inside the window, shifting it rather than cropping.
    margins: Theme.space.s2
    transformOrigin: above ? T.Popup.Bottom : T.Popup.Top
    y: !parent ? 0 : above ? -implicitHeight - gap : parent.height + gap

    onAboutToShow: {
        const window = parent ? parent.Window.window : null
        if (!window) {
            above = false
            return
        }
        const top = parent.mapToItem(null, 0, 0).y
        const room = window.height - margins
        const below = room - (top + parent.height + gap)
        const over = top - gap - margins
        above = below < implicitHeight && over > below
    }


    background: MeridianSurface {}

    enter: Transition {
        ParallelAnimation {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.fade(Motion.overlay) }
            NumberAnimation {
                property: "scale"; from: Motion.overlayEnterScale; to: 1; duration: Motion.overlay
                easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.enter
            }
        }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.fade(Motion.exit) }
    }
}
