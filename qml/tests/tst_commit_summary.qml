import QtQuick
import QtTest
import Meridian
import GitLama

// The commit summary's disclosure reveals the author details and the message
// body at the card's width; the subject, hash and details can be selected.
TestCase {
    id: summaryCase
    name: "CommitSummary"
    width: 600
    height: 600
    visible: true
    when: windowShown

    CommitSummaryCard {
        id: card
        width: 600
        height: Math.min(implicitHeight, 600)
        summary: ({
            commit: "e18c7891b2aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            parents: ["ea707fb5d1aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
            author: "Ada <ada@example.org>",
            committer: "Bob <bob@example.org>",
            authorTime: 1700000000,
            committerTime: 1700000100,
            subject: "Subject",
            body: "The body of the message",
            message: "Subject\n\nThe body of the message"
        })
    }

    function findBody(item) {
        if (item.text === "The body of the message")
            return item
        for (let i = 0; i < item.children.length; ++i) {
            const found = findBody(item.children[i])
            if (found)
                return found
        }
        return null
    }

    function test_disclosure_shows_body() {
        const collapsed = card.implicitHeight
        card.expanded = true
        tryVerify(() => card.implicitHeight > collapsed + 40, 2000, "card grows: " + card.implicitHeight)
        const body = findBody(card)
        verify(body !== null)
        tryVerify(() => body.width > 300, 2000, "body width " + body.width)
        verify(body.height > 0)
        tryVerify(() => body.mapToItem(card, 0, 0).y + body.height <= card.height, 2000,
                  "body inside card at height " + card.height)
        verify(body.visible)
    }

    function byName(item, name) {
        if (item.objectName === name)
            return item
        for (let i = 0; i < item.children.length; ++i) {
            const found = byName(item.children[i], name)
            if (found)
                return found
        }
        return null
    }

    function test_details_can_be_selected() {
        card.expanded = false
        const subject = byName(card, "commit-summary-subject")
        verify(subject !== null)
        verify(subject.selectByMouse, "the subject selects with the mouse")
        subject.selectAll()
        compare(subject.selectedText, "Subject")
        compare(subject.font.pixelSize, Theme.type.heading.pixelSize, "the subject keeps the heading type")

        const hash = byName(card, "commit-summary-hash")
        hash.selectAll()
        compare(hash.selectedText, "e18c7891b2")

        // Dragging across the subject selects instead of disclosing.
        mouseDrag(subject, 1, subject.height / 2, subject.contentWidth, 0)
        verify(subject.selectedText.length > 0, "drag selects: " + subject.selectedText)
        verify(!card.expanded)

        const disclosure = byName(card, "commit-summary-disclosure")
        mouseClick(disclosure)
        verify(card.expanded, "the chevron discloses the details")
        const properties = byName(card, "commit-summary-properties")
        const values = properties.properties.map(entry => entry.value)
        verify(values.indexOf(card.summary.commit) >= 0, "the full hash is listed")
        verify(values.indexOf(card.summary.parents[0]) >= 0, "the parent is listed")
        verify(values.indexOf(card.authorDate) >= 0, "the author date is listed")
        verify(byName(card, "commit-summary-body").selectByMouse)
        mouseClick(disclosure)
        verify(!card.expanded)
    }
}
