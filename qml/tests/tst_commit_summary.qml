import QtQuick
import QtTest
import GitLama

// The commit summary's disclosure reveals the author details and the message
// body at the card's width.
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
}
