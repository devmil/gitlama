import QtQuick
import QtTest
import GitLama

Item {
    id: root
    width: 800
    height: 120

    QtObject {
        id: workspace
        signal groupCreated(int groupId)
        property int activeTabId: 12
        property var groups: []
        property var tabs: [
            { id: 11, entryId: 7, representativeId: 12, phase: "open", label: "same", mainWorktree: true },
            { id: 12, entryId: 7, representativeId: 12, phase: "open", label: "same" },
            { id: 13, entryId: 13, representativeId: 13, phase: "open", label: "same" }
        ]
        property int activated: -1
        property var closed: []
        function activateTab(id) { activated = id }
        function closeTabs(ids) { closed = ids }
    }

    Component {
        id: tabsComponent
        RepositoryTabs { width: root.width }
    }

    TestCase {
        name: "RepositoryTabs"
        when: windowShown

        function cleanupTestCase() {
            Store.workspace = null
        }

        function test_strip_id_can_outlive_its_tab() {
            Store.workspace = workspace
            const view = createTemporaryObject(tabsComponent, root)
            verify(view !== null)
            const strip = findChild(view, "repository-tab-strip")
            verify(strip !== null)
            compare(strip.tabs.length, 2)
            compare(strip.activeTab, 7)
            strip.activated(7)
            compare(workspace.activated, 12)
            strip.closeRequested(7)
            compare(workspace.closed, [11, 12])
        }
    }
}
