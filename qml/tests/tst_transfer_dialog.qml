import QtQuick
import QtTest
import Meridian
import GitLama

// The push dialog defaults to the payload's initialRemote and warns clearly
// when pushing will create a new branch on the selected remote.
Item {
    id: root
    width: 640
    height: 480

    Component {
        id: dialogComponent
        TransferDialog {}
    }

    TestCase {
        name: "TransferDialog"
        when: windowShown

        function pushPayload(overrides) {
            const base = {
                kind: "push",
                initialForce: false,
                initialRemote: "source",
                initialPullStrategy: "fastForwardOnly",
                branch: "feature",
                currentBranch: "feature",
                currentUpstream: "refs/remotes/source/feature",
                dirty: false,
                remotes: ["origin", "source"],
                remoteBranches: [
                    { remote: "origin", branches: ["main"] },
                    { remote: "source", branches: ["main", "feature"] },
                ],
                branches: [
                    { name: "main", hasUpstream: true },
                    { name: "feature", hasUpstream: true },
                    { name: "local-only", hasUpstream: false },
                ],
                tags: [],
            }
            if (overrides) {
                for (const key in overrides)
                    base[key] = overrides[key]
            }
            return base
        }

        function test_push_to_existing_remote_branch_hides_creation_notice() {
            const dialog = createTemporaryObject(dialogComponent, root)
            dialog.ask(1, pushPayload())
            compare(dialog.remote, "source")
            verify(!dialog.createsRemoteBranch)
            const banner = findChild(dialog, "transfer-new-remote-branch")
            verify(banner !== null)
            verify(!banner.visible)
            dialog.close()
        }

        function test_push_to_remote_without_branch_warns_about_creating_branch() {
            const dialog = createTemporaryObject(dialogComponent, root)
            dialog.ask(2, pushPayload())
            const banner = findChild(dialog, "transfer-new-remote-branch")
            verify(banner !== null)
            verify(!banner.visible)

            // Switching to a remote that does not have "feature" shows a warning
            // because the branch already tracks another upstream.
            dialog.remote = "origin"
            verify(dialog.createsRemoteBranch)
            verify(banner.visible)
            compare(banner.tone, MeridianBanner.Warning)
            compare(banner.message, L10n.tn("transferPushCreatesBranch", { branch: "feature", remote: "origin" }))
            dialog.close()
        }

        function test_push_of_untracked_branch_shows_info_creation_notice() {
            const dialog = createTemporaryObject(dialogComponent, root)
            dialog.ask(3, pushPayload({
                initialRemote: "origin",
                branch: "local-only",
                currentBranch: "local-only",
                currentUpstream: null,
            }))
            const banner = findChild(dialog, "transfer-new-remote-branch")
            verify(banner !== null)
            verify(dialog.createsRemoteBranch)
            verify(banner.visible)
            compare(banner.tone, MeridianBanner.Info)
            compare(banner.message, L10n.tn("transferPushCreatesBranch", { branch: "local-only", remote: "origin" }))
            dialog.close()
        }

        function test_non_push_transfers_never_show_creation_notice() {
            const dialog = createTemporaryObject(dialogComponent, root)
            dialog.ask(4, pushPayload({
                kind: "pull",
                initialRemote: "origin",
                branch: "feature",
            }))
            const banner = findChild(dialog, "transfer-new-remote-branch")
            verify(banner !== null)
            verify(!dialog.createsRemoteBranch)
            verify(!banner.visible)
            dialog.close()
        }
    }
}
