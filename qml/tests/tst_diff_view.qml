import QtQuick
import QtTest
import Meridian
import GitLama

// The diff shows its lines and scrolls: vertically with the wheel, and its
// text sideways under the fixed gutters with Shift+wheel, a sideways swipe or
// the sideways part of a diagonal one.
Item {
    id: root
    width: 500
    height: 300

    function line(index, kind, text) {
        return {
            stableId: "line-" + index, kind: kind, loading: false,
            oldLine: kind === "addition" ? 0 : index, newLine: kind === "deletion" ? 0 : index,
            text: text, runsOld: [], runsNew: [], marks: [], fileKind: "text",
            oldPath: "a.txt", newPath: "a.txt", invalid: false, hunkRange: "", hunkText: ""
        }
    }

    // Stands in for the Rust diff model: the rows plus the calls DiffView makes.
    function fakeModel(count) {
        const rows = [line(0, "hunk", "@@ -1 +1 @@")]
        for (let i = 1; i < count; ++i)
            rows.push(line(i, i % 3 === 0 ? "addition" : i % 3 === 1 ? "deletion" : "context",
                           i === 2 ? "x".repeat(400) : "line " + i))
        rows.count = () => rows.length
        rows.setLatin1 = () => {}
        rows.setPalette = () => {}
        rows.demandSyntax = () => {}
        rows.changeMap = buckets => new Array(buckets).fill(0)
        rows.hunkHeaderFor = () => null
        rows.hunkFrom = () => -1
        rows.lineIds = (first, last) => rows.slice(first, last + 1).map(row => row.stableId)
        rows.firstIndexOf = () => -1
        rows.selectionText = () => ""
        rows.selectionHasChange = () => false
        rows.textBetween = () => ""
        return rows
    }

    Component {
        id: diffComponent
        DiffView { width: root.width; height: root.height }
    }

    TestCase {
        name: "DiffView"
        when: windowShown

        function makeDiff(count) {
            const diff = createTemporaryObject(diffComponent, root)
            verify(diff !== null)
            diff.model = fakeModel(count)
            tryVerify(() => diff.maximumOffset > 0, 2000, "the long line is wider than the view")
            return diff
        }
        function list(diff) {
            let found = null
            const visit = item => {
                for (const child of item.children) {
                    if (found)
                        return
                    if (child instanceof ListView) {
                        found = child
                        return
                    }
                    visit(child)
                }
            }
            visit(diff)
            verify(found !== null)
            return found
        }

        function test_lines_render() {
            const diff = makeDiff(60)
            const view = list(diff)
            tryVerify(() => view.count === 60)
            verify(view.contentHeight > diff.height)
        }

        function test_wheel_scrolls_vertically_only() {
            const diff = makeDiff(200)
            const view = list(diff)
            mouseWheel(view, 100, 100, 0, -240)
            tryVerify(() => view.contentY > 0, 2000)
            compare(diff.textOffset, 0)
        }

        function test_shift_wheel_scrolls_text_sideways() {
            const diff = makeDiff(60)
            const view = list(diff)
            mouseWheel(view, 100, 100, 0, -120, Qt.NoButton, Qt.ShiftModifier)
            tryVerify(() => diff.textOffset > 0, 2000)
            compare(view.contentY, view.originY)
        }

        function test_sideways_swipe_scrolls_text() {
            const diff = makeDiff(60)
            const view = list(diff)
            mouseWheel(view, 100, 100, -120, 0)
            tryVerify(() => diff.textOffset > 0, 2000)
        }

        function test_horizontal_wheel_and_gesture_scroll_inside_list() {
            const diff = makeDiff(60)
            const view = list(diff)
            const hHandler = findChild(view, "diff-horizontal-wheel")
            verify(hHandler !== null, "horizontal WheelHandler lives inside the diff ListView")
            // Mouse horizontal wheel notch carrying Wayland libinput's small pixelDelta:
            // must use the full horizontal step from angleDelta, not the 15 px pixelDelta.
            hHandler.handleHorizontalWheel({
                angleDelta: Qt.point(-120, 0),
                pixelDelta: Qt.point(-15, 0),
                phase: Qt.NoScrollPhase,
                modifiers: Qt.NoModifier,
                accepted: true,
            })
            verify(diff.textOffset >= 60, "expected full horizontal step, got " + diff.textOffset)
            const afterNotch = diff.textOffset
            // Pure horizontal touchpad gesture (ScrollUpdate) follows pixelDelta 1:1.
            hHandler.handleHorizontalWheel({
                angleDelta: Qt.point(-30, 0),
                pixelDelta: Qt.point(-40, 0),
                phase: Qt.ScrollUpdate,
                modifiers: Qt.NoModifier,
                accepted: true,
            })
            compare(diff.textOffset, Math.min(diff.maximumOffset, afterNotch + 40))
            // Diagonal event is left unaccepted so the vertical MeridianWheelScroll owns it once.
            const diag = {
                angleDelta: Qt.point(-120, -120),
                pixelDelta: Qt.point(-20, -20),
                phase: Qt.ScrollUpdate,
                modifiers: Qt.NoModifier,
                accepted: true,
            }
            const beforeDiag = diff.textOffset
            hHandler.handleHorizontalWheel(diag)
            compare(diag.accepted, false)
            compare(diff.textOffset, beforeDiag)
        }

        function test_diagonal_swipe_keeps_its_sideways_part() {
            const diff = makeDiff(200)
            const view = list(diff)
            mouseWheel(view, 100, 100, -120, -120)
            tryVerify(() => diff.textOffset > 0 && view.contentY > 0, 2000)
        }

        function test_a_rename_without_changes_shows_the_lama() {
            const diff = createTemporaryObject(diffComponent, root)
            const rows = fakeModel(1)
            rows[0] = Object.assign(line(0, "file", "src/New.swift"), { fileKind: "renamed", oldPath: "lib/New.swift", newPath: "src/New.swift" })
            rows.soleRename = () => ({ kind: "renamed", oldPath: "lib/New.swift", newPath: "src/New.swift" })
            diff.model = rows
            const state = findChild(diff, "diffRenameUnchanged")
            verify(state.visible)
            verify(state.moved, "another folder is a move")
            tryVerify(() => findChild(state, "meridianEmptyStateIllustration").item !== null)
            compare(findChild(state, "meridianEmptyStateIllustration").item.scene, "moved")
        }

        function test_a_diff_with_lines_shows_no_lama() {
            const diff = makeDiff(60)
            verify(!findChild(diff, "diffRenameUnchanged").visible)
        }

        function test_sideways_offset_stays_within_the_text() {
            const diff = makeDiff(60)
            diff.scrollText(-1e6)
            compare(diff.textOffset, diff.maximumOffset)
            diff.scrollText(1e6)
            compare(diff.textOffset, 0)
        }

        Component {
            id: diffFindHarness
            Item {
                width: 480; height: 40
                property alias findBar: findBar
                property alias fakeSearcher: fakeSearcher
                property var positioned: []
                QtObject {
                    id: fakeSearcher
                    property var calls: []
                    signal diffSearched(string query, bool caseSensitive, var rows)
                    function searchDiff(query, caseSensitive) {
                        calls.push({ query: query, caseSensitive: caseSensitive })
                        const rows = caseSensitive ? [4] : [4, 12, 20]
                        diffSearched(query, caseSensitive, rows)
                    }
                }
                QtObject {
                    id: fakeView
                    property var searchMatches: []
                    property int currentSearch: -1
                    function positionAt(row) { positioned.push(row) }
                }
                DiffFind {
                    id: findBar
                    width: parent.width
                    searcher: fakeSearcher
                    view: fakeView
                    diffKey: "file.txt:unstaged"
                }
            }
        }

        function test_diff_find_searches_live_and_steps_through_matches() {
            const harness = createTemporaryObject(diffFindHarness, root)
            const find = harness.findBar
            find.searchField.text = "needle"
            find.edited("needle")
            tryVerify(() => harness.fakeSearcher.calls.length === 1, 1000)
            compare(find.matchCount, 3)
            compare(find.currentMatch, 0)
            compare(find.view.searchMatches, [4, 12, 20])
            compare(find.view.currentSearch, 4)
            compare(harness.positioned[harness.positioned.length - 1], 4)

            find.next()
            compare(find.currentMatch, 1)
            compare(find.view.currentSearch, 12)
            find.previous()
            compare(find.currentMatch, 0)
            compare(find.view.currentSearch, 4)
            find.previous()
            compare(find.currentMatch, 2)
            compare(find.view.currentSearch, 20)

            find.caseSensitiveToggled(true)
            compare(harness.fakeSearcher.calls.length, 2)
            compare(find.matchCount, 1)
            compare(find.view.currentSearch, 4)

            find.searchField.text = ""
            find.edited("")
            compare(find.matchCount, 0)
            compare(find.view.searchMatches.length, 0)
            compare(find.view.currentSearch, -1)
        }

        Component {
            id: resizeDiffHarness
            DiffView {
                width: 640
                height: 320
                showMinimap: true
                model: ListModel {
                    id: resizeRows
                    function count() { return resizeRows.count }
                    function setLatin1() {}
                    function setPalette() {}
                    function demandSyntax() {}
                    function soleRename() { return null }
                    function hunkHeaderFor() { return null }
                    function changeMap(buckets) {
                        const out = []
                        for (let i = 0; i < buckets; ++i)
                            out.push(i % 4 === 0 ? 1 : 0)
                        return out
                    }
                    ListElement {
                        stableId: "l1"; kind: "addition"; loading: false
                        oldLine: 0; newLine: 1; text: "let x = 1;"
                        runsOld: []; runsNew: []; marks: []
                        fileKind: ""; oldPath: ""; newPath: ""
                        invalid: false; hunkRange: ""; hunkText: ""
                    }
                }
            }
        }

        function test_resize_holds_layout_width_and_minimap_height_then_settles() {
            const view = createTemporaryObject(resizeDiffHarness, root)
            verify(view !== null)
            const minimap = findChild(view, "diff-minimap")
            verify(minimap !== null)
            tryVerify(() => minimap.paintedHeight === 320, 500)

            // Resize both dimensions: paintedHeight stays held while resizing,
            // then settles to the new height after resizeSettleDebounce.
            view.width = 480
            view.height = 220
            compare(minimap.paintedHeight, 320)
            tryVerify(() => minimap.paintedHeight === 220, GitLamaLayout.resizeSettleDebounce + 400)
        }
    }
}
