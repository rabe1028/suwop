import SuwopShell
import SwiftUI

/// Actual ordinary Gallery/viewer/session UI; no journal is seeded for a workflow.
@MainActor struct InteractiveImmichArchiveHost: View {
    private static var startsAtLiveParentCancellation: Bool {
        VRTLaunch.arguments.contains("--start-at-live-parent-cancellation")
    }

    @State private var fixture: ImmichArchivePhotoFixture?
    @State private var preparedInitialCancellation = false
    @Environment(\.scenePhase) private var phase

    var body: some View {
        Group {
            if let fixture, let model = fixture.model {
                let startsAtCancellation = Self.startsAtLiveParentCancellation && fixture.server.liveParent
                ArchiveFixtureContent(
                    fixture: fixture,
                    model: model,
                    server: fixture.server,
                    session: model.immichArchive,
                    initialViewer: startsAtCancellation ? ImmichArchiveFixtureServer.key : nil
                ).task {
                    if startsAtCancellation {
                        await openLiveParentCancellation(fixture, model: model)
                    }
                }
            } else {
                ProgressView("Fixture loading")
            }
        }.background(NativeScenePresentationAnchor(sceneID: ImmichArchivePhotoFixture.sceneID))
            .environment(\.dynamicTypeSize, largeText ? .accessibility3 : .large)
            .onAppear {
                for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
                    for window in scene.windows {
                        window.traitOverrides
                            .preferredContentSizeCategory = largeText ? .accessibilityExtraLarge : .large
                    }
                }
            }
            .onChange(of: phase) { _, value in
                let native: ProtectionScenePhase = value == .active ? .active : value == .inactive ? .inactive :
                    .background
                fixture?.model?.immichArchive.sceneChanged(sceneID: ImmichArchivePhotoFixture.sceneID, phase: native)
            }
            .task {
                do {
                    let created = try ImmichArchivePhotoFixture(
                        video: VRTLaunch.arguments.contains("--archive-video"),
                        liveParent: VRTLaunch.arguments.contains("--archive-live-parent")
                    )
                    let lostReply = VRTLaunch.arguments.contains("--lost-archive-response")
                    if lostReply {
                        created.server.fault = .lostResponse
                    }
                    try await created.start().numberOperationsInOrder()
                    created.shell.presentArchiveConfirmation = created.shell.archiveConfirmation.present
                    fixture = created
                } catch { print("IMMICH_ARCHIVE_FIXTURE_FAILED") }
            }
    }

    private func openLiveParentCancellation(_ fixture: ImmichArchivePhotoFixture, model: LibraryModel) async {
        guard !preparedInitialCancellation else { return }
        let sceneID = ImmichArchivePhotoFixture.sceneID
        do {
            try await fixture.settle {
                guard let window = NativeScenePresentationAnchors.shared.window(for: sceneID),
                      window.windowScene?.activationState == .foregroundActive,
                      let root = window.rootViewController,
                      let viewer = root.presentedViewController
                else { return false }
                return root.viewIfLoaded?.window === window && root.transitionCoordinator == nil
                    && viewer.viewIfLoaded?.window === window && viewer.presentedViewController == nil
                    && !viewer.isBeingPresented && !viewer.isBeingDismissed && viewer.transitionCoordinator == nil
                    && !model.immichArchive.busy
                    && model.immichArchive.view(for: sceneID) != nil
            }
            // SwiftUI can restart the presentation task. Seed the prompt once per fixture.
            guard !Task.isCancelled, !preparedInitialCancellation else { return }
            preparedInitialCancellation = true
            model.immichArchive.prepare(key: ImmichArchiveFixtureServer.key, to: .archive, sceneID: sceneID)
        } catch { print("IMMICH_ARCHIVE_CANCELLATION_FIXTURE_FAILED") }
    }

    private var largeText: Bool {
        VRTLaunch.arguments.contains("--large-text")
    }
}

@MainActor private struct ArchiveFixtureContent: View {
    @ObservedObject var fixture: ImmichArchivePhotoFixture
    @ObservedObject var model: LibraryModel
    @ObservedObject var server: ImmichArchiveFixtureServer
    @ObservedObject var session: ImmichArchiveSession
    let initialViewer: AssetKey?

    var body: some View {
        VStack {
            GalleryView(
                archiveFixtureModel: model,
                sceneID: ImmichArchivePhotoFixture.sceneID,
                initialViewer: initialViewer
            ).environment(\.protectionSceneID, ImmichArchivePhotoFixture.sceneID)
            HStack {
                Text("writes=\(fixture.writes)").accessibilityIdentifier("archiveFixtureWrites")
                Text("attempts=\(server.mutationAttempts)").accessibilityIdentifier("archiveFixtureAttempts")
                Text("source=\(server.record["visibility"].string ?? "unknown")")
                    .accessibilityIdentifier("archiveFixtureSource")
                Text("scans=\(server.scans)").accessibilityIdentifier("archiveFixtureScans")
            }.font(.caption2)
            HStack {
                Text("auth=\(server.authenticationRequests)").accessibilityIdentifier("archiveFixtureAuthentication")
                Text("device=\(fixture.deviceAuthCalls)").accessibilityIdentifier("archiveFixtureDeviceAuth")
                Text("busy=\(session.busy ? 1 : 0)").accessibilityIdentifier("archiveFixtureBusy")
                Text("albums=\(server.intactAlbumCount)").accessibilityIdentifier("archiveFixtureAlbums")
                Text(server.originalsIntact ? "original=intact" : "original=changed")
                    .accessibilityIdentifier("archiveFixtureOriginal")
            }.font(.caption2)
            if server.liveParent {
                HStack {
                    Text("related=\(server.relatedAssetsIntact ? "unchanged" : "changed"),reads=\(server.relatedReads)")
                        .accessibilityIdentifier("archiveFixtureRelated")
                    Text("confirmations=\(fixture.confirmationRequests)")
                        .accessibilityIdentifier("archiveFixtureConfirmations")
                }.font(.caption2)
            }
        }
    }
}
