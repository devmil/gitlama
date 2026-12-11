import QtQuick
import QtTest
import GitLama

// Relative dates follow RelativeClock: a shown "minutes ago" advances when the
// clock ticks, the clock ticks on the next wall-clock minute, and ISO dates
// never depend on it.
TestCase {
    id: clockCase
    name: "RelativeClock"

    readonly property real authored: 1700000000
    // A plain object: counting into it does not notify, so it adds no dependency.
    readonly property var evaluations: ({ relative: 0, iso: 0 })

    Text {
        id: relative
        text: { clockCase.evaluations.relative += 1; return Labels.historyDate(clockCase.authored, "relative") }
    }
    Text {
        id: iso
        text: { clockCase.evaluations.iso += 1; return Labels.historyDate(clockCase.authored, "iso") }
    }

    function cleanup() {
        RelativeClock.now = Date.now()
    }

    function test_relative_date_follows_the_clock() {
        RelativeClock.now = authored * 1000 + 5 * 60000
        compare(relative.text, L10n.tn("historyDateMinutes", { count: 5 }))
        RelativeClock.now = authored * 1000 + 2 * 3600000
        compare(relative.text, L10n.tn("historyDateHours", { count: 2 }))
    }

    function test_iso_date_does_not_read_the_clock() {
        const relativeBefore = evaluations.relative
        const isoBefore = evaluations.iso
        RelativeClock.now = authored * 1000 + 7 * 60000
        compare(evaluations.relative, relativeBefore + 1)
        compare(evaluations.iso, isoBefore)
    }

    function test_clock_ticks_on_the_next_minute() {
        RelativeClock._tick()
        verify(RelativeClock._timer.running)
        const due = RelativeClock.now + RelativeClock._timer.interval
        compare(Math.floor(due / 60000) * 60000 + 50, due)
        verify(RelativeClock._timer.interval <= 60050)
    }
}
