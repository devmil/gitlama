pragma Singleton
import QtQuick

// The time relative dates ("5 minutes ago") are measured from. `now` advances
// once a minute, on the wall clock's minute, the finest step a relative date
// shows, so a binding that reads it re-evaluates once a minute and only while
// its item exists (a list's off-screen rows hold no binding). Bindings read
// `now` only in the relative format, so ISO and local dates never re-evaluate.
// The clock pauses while the application is hidden or suspended and catches up
// when it returns; a late tick after sleep reads the real time.
QtObject {
    id: clock

    /// Milliseconds since the epoch at the last tick.
    property real now: Date.now()

    readonly property bool _awake: Application.state !== Qt.ApplicationHidden
                                   && Application.state !== Qt.ApplicationSuspended

    on_AwakeChanged: _awake ? _tick() : _timer.stop()
    Component.onCompleted: _tick()

    function _tick() {
        const time = Date.now()
        now = time
        // A little past the next minute, so the tick never lands just before it.
        _timer.interval = 60000 - time % 60000 + 50
        _timer.restart()
    }

    property Timer _timer: Timer {
        repeat: false
        onTriggered: clock._tick()
    }
}
