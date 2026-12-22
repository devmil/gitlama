pragma ComponentBehavior: Bound
import QtQuick

// Inline spellcheck overlay and helper for a TextInput or TextEdit (including
// T.TextField, T.TextArea and TextEdit.RichText).
//
// Reads a platform checker from `checker` (defaulting to `Theme.spellChecker`)
// with four methods:
//   check(text, language)       -> Array of { start, length } (UTF-16 offsets) or JSON string
//   suggestions(word, language) -> Array of strings or JSON string
//   learn(word, language)       -> adds word to the user dictionary
//   ignore(word, language)      -> ignores word for the current session
//
// Optional checker properties:
//   available (bool): when false, checking is disabled cleanly.
//   revision (int):   incrementing it rechecks every attached field.
Item {
    id: spellCheck

    /// The TextInput or TextEdit (a T.TextField, T.TextArea or TextEdit).
    property Item target: parent
    /// The target seen dynamically: text controls share no common type.
    readonly property var field: target
    /// The spell-check backend; defaults to Theme.spellChecker.
    property var checker: Theme.spellChecker
    /// Language tag (empty uses the platform default).
    property string language: Theme.spellCheckLanguage
    /// Debounce delay in milliseconds while typing.
    property int debounceMs: 250
    /// Wavy underline colour from Meridian tokens.
    property color underlineColor: Theme.colors.danger

    readonly property bool _secret: field !== null
        && field.echoMode !== undefined
        && field.echoMode !== TextInput.Normal
    readonly property bool _readOnly: field !== null && field.readOnly === true
    readonly property bool _checkerAvailable: checker !== null
        && checker !== undefined
        && typeof checker.check === "function"
        && checker.available !== false
    readonly property bool active: enabled && field !== null && _checkerAvailable && !_readOnly && !_secret

    /// Misspelled ranges in the current plain text: [{ start, length, word }].
    readonly property var misspellings: _misspellings
    readonly property bool hasMisspellings: _misspellings.length > 0

    property var _misspellings: ([])
    property var _allMisspellings: ([])
    property bool _typing: false
    property int _lastCursorPosition: -1
    readonly property int _checkerRevision: checker && checker.revision !== undefined ? Number(checker.revision) : 0

    anchors.fill: parent
    z: 1
    visible: active && hasMisspellings
    // Clip to the text viewport so underlines never bleed over leading icons
    // or trailing controls inside a TextField.
    clip: true

    function _plainText() {
        if (!field)
            return ""
        const len = field.length ?? 0
        if (len <= 0)
            return ""
        if (typeof field.getText === "function")
            return String(field.getText(0, len))
        return String(field.text ?? "")
    }

    function _isComposing() {
        return field !== null && field.preeditText !== undefined && String(field.preeditText).length > 0
    }

    function _parseList(raw) {
        if (raw === null || raw === undefined)
            return []
        if (typeof raw === "string") {
            if (raw.length === 0)
                return []
            try {
                const parsed = JSON.parse(raw)
                return Array.isArray(parsed) ? parsed : []
            } catch (e) {
                return []
            }
        }
        if (Array.isArray(raw))
            return raw
        if (raw.length !== undefined) {
            const copy = []
            for (let i = 0; i < raw.length; i += 1)
                copy.push(raw[i])
            return copy
        }
        return []
    }

    function _filterActiveWord(entries) {
        if (!_typing || !field || !field.activeFocus)
            return entries
        const cursor = field.cursorPosition ?? -1
        if (cursor < 0)
            return entries
        const filtered = []
        for (let i = 0; i < entries.length; i += 1) {
            const entry = entries[i]
            if (cursor >= entry.start && cursor <= entry.start + entry.length)
                continue
            filtered.push(entry)
        }
        return filtered
    }

    function _applyVisibleMisspellings() {
        const next = _filterActiveWord(_allMisspellings)
        _misspellings = next
        _repaint()
    }

    /// Runs a spell check immediately (bypassing debounce).
    function recheckNow() {
        debounceTimer.stop()
        if (!active || !checker || typeof checker.check !== "function" || checker.available === false) {
            _allMisspellings = []
            _misspellings = []
            _repaint()
            return
        }
        if (_isComposing())
            return
        const text = _plainText()
        if (text.length === 0) {
            _allMisspellings = []
            _misspellings = []
            _repaint()
            return
        }
        const raw = _parseList(checker.check(text, language))
        const normalized = []
        for (let i = 0; i < raw.length; i += 1) {
            const item = raw[i]
            if (!item)
                continue
            const start = Number(item.start)
            const length = Number(item.length)
            if (isNaN(start) || isNaN(length) || length <= 0 || start < 0 || start + length > text.length)
                continue
            normalized.push({
                start: start,
                length: length,
                word: text.slice(start, start + length)
            })
        }
        _allMisspellings = normalized
        _applyVisibleMisspellings()
    }

    /// Schedules a debounced spell check.
    function recheck() {
        if (!active) {
            debounceTimer.stop()
            _allMisspellings = []
            _misspellings = []
            return
        }
        debounceTimer.restart()
    }

    /// Returns the misspelling covering UTF-16 `pos`, or null.
    function misspellingAt(pos) {
        if (!active || pos < 0)
            return null
        for (let i = 0; i < _misspellings.length; i += 1) {
            const entry = _misspellings[i]
            if (pos >= entry.start && pos <= entry.start + entry.length)
                return entry
        }
        return null
    }

    /// Returns the misspelling at local target coordinates `(x, y)`, or null.
    function misspellingAtPoint(x, y) {
        if (!active || !field || typeof field.positionAt !== "function")
            return null
        const pos = field.positionAt(x, y)
        const direct = misspellingAt(pos)
        if (direct)
            return direct
        if (pos > 0)
            return misspellingAt(pos - 1)
        return null
    }

    /// Returns up to `maxCount` replacement suggestions for `word`.
    function suggestionsFor(word, maxCount) {
        if (!active || !word || typeof checker.suggestions !== "function")
            return []
        const limit = maxCount !== undefined ? maxCount : 5
        const list = _parseList(checker.suggestions(String(word), language))
        const result = []
        for (let i = 0; i < list.length && result.length < limit; i += 1) {
            const candidate = String(list[i])
            if (candidate.length > 0 && result.indexOf(candidate) < 0)
                result.push(candidate)
        }
        return result
    }

    /// Replaces `entry` (`{ start, length }`) with `replacement`, preserving
    /// surrounding rich-text formatting in TextEdit.RichText.
    function replaceMisspelling(entry, replacement) {
        if (!field || !entry)
            return false
        const start = entry.start
        const end = entry.start + entry.length
        const len = field.length ?? 0
        if (start < 0 || end > len)
            return false
        const text = String(replacement)
        if (typeof field.remove === "function" && typeof field.insert === "function") {
            if (field.textFormat !== undefined && field.textFormat === TextEdit.RichText
                    && typeof field.getFormattedText === "function") {
                // QQuickTextEdit::insert() parses HTML when textFormat is
                // RichText, which would drop inline formatting on plain text.
                // Rewriting the word inside the existing formatted fragment
                // preserves bold, italic, colour, font and link styling.
                const oldWord = typeof field.getText === "function" ? String(field.getText(start, end)) : String(entry.word ?? "")
                const formatted = String(field.getFormattedText(start, end))
                const startMarker = "<!--StartFragment-->"
                const endMarker = "<!--EndFragment-->"
                const fragStart = formatted.indexOf(startMarker)
                const fragEnd = formatted.indexOf(endMarker)
                let html = Theme.escapeHtml(text)
                if (fragStart >= 0 && fragEnd > fragStart) {
                    const fragment = formatted.slice(fragStart + startMarker.length, fragEnd)
                    const escapedOld = Theme.escapeHtml(oldWord)
                    if (escapedOld.length > 0 && fragment.indexOf(escapedOld) >= 0)
                        html = fragment.replace(escapedOld, Theme.escapeHtml(text))
                }
                field.remove(start, end)
                field.insert(start, html)
            } else {
                field.remove(start, end)
                field.insert(start, text)
            }
            field.cursorPosition = start + text.length
            _typing = false
            recheckNow()
            return true
        }
        return false
    }

    /// Adds `word` to the user dictionary and rechecks.
    function learn(word) {
        if (!active || !word || typeof checker.learn !== "function")
            return
        checker.learn(String(word), language)
        _typing = false
        recheckNow()
    }

    /// Ignores `word` for the current session and rechecks.
    function ignore(word) {
        if (!active || !word || typeof checker.ignore !== "function")
            return
        checker.ignore(String(word), language)
        _typing = false
        recheckNow()
    }

    signal _paintRequested()

    function _repaint() {
        if (visible && underlineLoader.active)
            _paintRequested()
    }

    onActiveChanged: {
        if (active)
            recheckNow()
        else {
            debounceTimer.stop()
            _allMisspellings = []
            _misspellings = []
            _repaint()
        }
    }
    onCheckerChanged: if (active) recheckNow()
    onLanguageChanged: if (active) recheckNow()
    on_CheckerRevisionChanged: if (active) recheckNow()
    onUnderlineColorChanged: _repaint()
    onWidthChanged: _repaint()
    onHeightChanged: _repaint()

    Component.onCompleted: {
        if (active)
            recheckNow()
    }

    Timer {
        id: debounceTimer
        interval: spellCheck.debounceMs
        repeat: false
        onTriggered: spellCheck.recheckNow()
    }

    Connections {
        target: spellCheck.field
        ignoreUnknownSignals: true
        function onTextChanged() {
            if (!spellCheck.active)
                return
            spellCheck._typing = spellCheck.field !== null && spellCheck.field.activeFocus === true
            spellCheck._lastCursorPosition = spellCheck.field ? (spellCheck.field.cursorPosition ?? -1) : -1
            spellCheck.recheck()
        }
        function onCursorPositionChanged() {
            if (!spellCheck.active || !spellCheck.field)
                return
            const pos = spellCheck.field.cursorPosition ?? -1
            // If the user jumped away from the word they were typing (e.g.
            // arrow keys or click), reveal any suppressed misspelling.
            if (spellCheck._typing && Math.abs(pos - spellCheck._lastCursorPosition) > 1) {
                spellCheck._typing = false
                spellCheck._applyVisibleMisspellings()
            }
            spellCheck._lastCursorPosition = pos
        }
        function onActiveFocusChanged() {
            if (!spellCheck.active || !spellCheck.field)
                return
            if (!spellCheck.field.activeFocus && spellCheck._typing) {
                spellCheck._typing = false
                if (debounceTimer.running)
                    spellCheck.recheckNow()
                else
                    spellCheck._applyVisibleMisspellings()
            }
        }
        function onPreeditTextChanged() {
            if (!spellCheck.active)
                return
            if (!spellCheck._isComposing())
                spellCheck.recheck()
        }
        function onContentWidthChanged() { spellCheck._repaint() }
        function onContentHeightChanged() { spellCheck._repaint() }
        function onWidthChanged() { spellCheck._repaint() }
        function onHeightChanged() { spellCheck._repaint() }
    }

    Loader {
        id: underlineLoader
        objectName: "meridian-spellcheck-underline-loader"
        anchors.fill: parent
        active: spellCheck.active && spellCheck._misspellings.length > 0
        visible: active
        sourceComponent: Item {
            id: viewport
            Connections {
                target: spellCheck
                function on_PaintRequested() { underlineCanvas.requestPaint() }
            }
            readonly property real padLeft: spellCheck.field && spellCheck.field.leftPadding !== undefined ? spellCheck.field.leftPadding : 0
            readonly property real padRight: spellCheck.field && spellCheck.field.rightPadding !== undefined ? spellCheck.field.rightPadding : 0
            readonly property real padTop: spellCheck.field && spellCheck.field.topPadding !== undefined ? spellCheck.field.topPadding : 0
            readonly property real padBottom: spellCheck.field && spellCheck.field.bottomPadding !== undefined ? spellCheck.field.bottomPadding : 0
            x: padLeft
            y: padTop
            width: Math.max(0, spellCheck.width - padLeft - padRight)
            height: Math.max(0, spellCheck.height - padTop - padBottom)
            clip: true

            Canvas {
                id: underlineCanvas
                objectName: "meridian-spellcheck-underline-canvas"
                x: -viewport.x
                y: -viewport.y
                width: spellCheck.width
                height: spellCheck.height
                renderStrategy: Canvas.Cooperative

                function segmentsFor(field, start, length) {
                    if (length <= 0 || typeof field.positionToRectangle !== "function")
                        return []
                    const first = field.positionToRectangle(start)
                    const last = field.positionToRectangle(start + length)
                    // Single-line segment (common fast path).
                    if (Math.abs(first.y - last.y) < 1 && last.x > first.x) {
                        return [{
                            x1: first.x,
                            x2: last.x,
                            y: first.y + first.height - 1.5
                        }]
                    }
                    // Multi-line wrapped word: split into one segment per visual line.
                    const segments = []
                    let segStart = first
                    let prevRect = first
                    for (let p = start + 1; p <= start + length; p += 1) {
                        const rect = field.positionToRectangle(p)
                        if (Math.abs(rect.y - segStart.y) >= 1) {
                            const prevEnd = field.positionToRectangle(p - 1)
                            const rightX = Math.max(prevEnd.x + prevEnd.width, prevRect.x)
                            if (rightX > segStart.x) {
                                segments.push({
                                    x1: segStart.x,
                                    x2: rightX,
                                    y: segStart.y + segStart.height - 1.5
                                })
                            }
                            segStart = rect
                        }
                        prevRect = rect
                    }
                    if (prevRect.x > segStart.x) {
                        segments.push({
                            x1: segStart.x,
                            x2: prevRect.x,
                            y: segStart.y + segStart.height - 1.5
                        })
                    }
                    return segments
                }

                onPaint: {
                    const ctx = getContext("2d")
                    if (!ctx)
                        return
                    ctx.clearRect(0, 0, width, height)
                    const field = spellCheck.field
                    if (!spellCheck.active || !field || spellCheck._misspellings.length === 0)
                        return
                    ctx.strokeStyle = spellCheck.underlineColor
                    ctx.lineWidth = 1.25
                    ctx.lineCap = "round"
                    ctx.lineJoin = "round"
                    const waveHalf = 2.0
                    const amplitude = 1.1
                    const list = spellCheck._misspellings
                    for (let i = 0; i < list.length; i += 1) {
                        const entry = list[i]
                        const segments = segmentsFor(field, entry.start, entry.length)
                        for (let s = 0; s < segments.length; s += 1) {
                            const seg = segments[s]
                            const x1 = seg.x1
                            const x2 = seg.x2
                            const y = seg.y
                            if (x2 - x1 < 2)
                                continue
                            ctx.beginPath()
                            ctx.moveTo(x1, y)
                            let x = x1
                            let dir = 1
                            while (x < x2) {
                                const nextX = Math.min(x + waveHalf, x2)
                                const midX = (x + nextX) / 2
                                ctx.quadraticCurveTo(midX, y + dir * amplitude, nextX, y)
                                x = nextX
                                dir = -dir
                            }
                            ctx.stroke()
                        }
                    }
                }
            }
        }
    }
}
