pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as C
import Meridian

// The shown commit's summary (CommitSummaryCard): subject, author, date,
// hash and parents; disclosed, the full hash and parents, the author,
// co-authors, dates, committer and the message body. The subject, hash and
// every disclosed value can be selected and copied. A long message scrolls
// inside the card.
Rectangle {
    id: card

    /// The inspector's `summary`.
    property var summary: ({})
    property var refs: []
    property bool expanded: false
    signal parentSelected(string commit)

    readonly property string author: summary.author ?? ""
    readonly property string committer: summary.committer ?? ""
    readonly property string coauthors: {
        const matches = (summary.message ?? "").match(/^Co-authored-by:\s*(.+)$/gmi) ?? []
        return matches.map(line => line.replace(/^Co-authored-by:\s*/i, "")).join(", ")
    }
    function when(seconds) {
        if (!seconds)
            return ""
        const date = new Date(seconds * 1000)
        return date.toLocaleDateString(Qt.locale(L10n.locale), "MMM d, yyyy") + " · "
            + date.toLocaleTimeString(Qt.locale(L10n.locale), "HH:mm")
    }
    readonly property string authorDate: when(summary.authorTime)
    readonly property string commitDate: when(summary.committerTime)

    color: Theme.colors.pane
    implicitHeight: content.implicitHeight + 2 * Theme.space.s5

    Flickable {
        id: scroller
        objectName: "commit-summary-scroll"
        anchors.fill: parent
        contentWidth: width
        contentHeight: content.implicitHeight + 2 * Theme.space.s5
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        MeridianWheelScroll { flickable: scroller }
        C.ScrollBar.vertical: MeridianScrollBar {}

        Column {
            id: content
            x: Theme.space.s5
            y: Theme.space.s5
            width: scroller.width - 2 * Theme.space.s5
            spacing: Theme.space.s3

            // The subject can be selected and copied; the chevron discloses
            // the details (MeridianDisclosure).
            Item {
                width: parent.width
                height: Math.max(subject.implicitHeight, toggle.height)
                MeridianSelectableText {
                    id: subject
                    objectName: "commit-summary-subject"
                    width: parent.width - toggle.width - Theme.space.s3
                    role: MeridianText.Heading
                    text: card.summary.subject ?? ""
                    Accessible.role: Accessible.StaticText
                    Accessible.name: text
                }
                MeridianIconButton {
                    id: toggle
                    objectName: "commit-summary-disclosure"
                    anchors.right: parent.right
                    y: Math.max(0, (Theme.type.headingLineHeight - height) / 2)
                    controlSize: MeridianButton.Small
                    iconName: "chevron-down"
                    turns: card.expanded ? 0.5 : 0
                    text: card.expanded ? L10n.t("historyHideDetails") : L10n.t("historyShowDetails")
                    onClicked: card.expanded = !card.expanded
                }
            }
            Flow {
                width: parent.width
                spacing: Theme.space.s4
                AuthorAvatar {
                    author: card.author
                    avatarHash: card.summary.avatarHash ?? ""
                }
                MeridianText {
                    role: MeridianText.Label
                    fontWeight: Font.DemiBold
                    text: card.author
                }
                MeridianText {
                    role: MeridianText.Label
                    text: card.authorDate
                    color: Theme.colors.inkMuted
                }
                Rectangle {
                    width: hash.implicitWidth + 12
                    height: hash.implicitHeight + 2
                    radius: Theme.radius.sm
                    color: Theme.colors.paneAlt
                    border.color: Theme.colors.line
                    MeridianSelectableText {
                        id: hash
                        objectName: "commit-summary-hash"
                        anchors.centerIn: parent
                        role: MeridianText.CodeSm
                        wrapMode: TextEdit.NoWrap
                        text: (card.summary.commit ?? "").substring(0, 10)
                        color: Theme.colors.inkMuted
                    }
                }
                Repeater {
                    model: card.summary.parents ?? []
                    delegate: MeridianText {
                        id: parentLink
                        required property string modelData
                        role: MeridianText.CodeSm
                        text: "← " + modelData.substring(0, 10)
                        color: Theme.colors.accentInk
                        HoverHandler { id: parentHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: card.parentSelected(parentLink.modelData) }
                        MeridianTooltip { shown: parentHover.hovered; text: parentLink.modelData }
                    }
                }
            }
            Flow {
                visible: card.refs.length > 0
                width: parent.width
                spacing: Theme.space.s2
                Repeater {
                    model: card.refs
                    delegate: RefChip {
                        required property var modelData
                        name: modelData.label
                        kind: modelData.kind === "remote" ? "remote" : modelData.kind === "tag" ? "tag" : "local"
                    }
                }
            }
            MeridianReveal {
                id: details
                width: parent.width
                shown: card.expanded
                // Bind to the reveal, not `parent`: the reveal's holder takes
                // its width from this column, so `parent.width` collapses to 0.
                Column {
                    width: details.width
                    spacing: Theme.space.s3
                    MeridianHairline { width: parent.width }
                    MeridianPropertyList {
                        width: parent.width
                        objectName: "commit-summary-properties"
                        properties: {
                            const list = [{ label: L10n.t("historyCommitId"), value: card.summary.commit ?? "", monospace: true }]
                            const parents = card.summary.parents ?? []
                            if (parents.length > 0)
                                list.push({ label: L10n.t("historyParents"), value: parents.join("\n"), monospace: true })
                            list.push({ label: L10n.t("historyAuthor"), value: card.author })
                            if (card.coauthors.length > 0)
                                list.push({ label: L10n.t("historyCoAuthors"), value: card.coauthors })
                            if (card.committer !== card.author)
                                list.push({ label: L10n.t("historyCommitter"), value: card.committer })
                            list.push({ label: L10n.t("historyAuthorDate"), value: card.authorDate })
                            if (card.commitDate !== card.authorDate)
                                list.push({ label: L10n.t("historyCommitDate"), value: card.commitDate })
                            return list
                        }
                    }
                    MeridianSelectableText {
                        objectName: "commit-summary-body"
                        visible: text.length > 0
                        width: parent.width
                        text: card.summary.body ?? ""
                        wrapMode: Text.Wrap
                    }
                }
            }
        }
    }
}
