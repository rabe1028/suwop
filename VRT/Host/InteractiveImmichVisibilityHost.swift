import SuwopShell
import SwiftUI

/// Actual Gallery/viewer/session navigation backed by one disposable C2 server.
@MainActor struct InteractiveImmichVisibilityHost: View {
    private static let opensVideoLockConfirmation = CommandLine.arguments.contains("--start-at-video-lock-confirmation")
    @State private var fixture: ImmichVisibilityPhotoFixture?
    @State private var showLockedPhotos = opensVideoLockConfirmation ||
        CommandLine.arguments.contains("--start-at-locked-history")
    @Environment(\.scenePhase) private var phase

    var body: some View {
        Group {
            if let fixture, let model = fixture.model {
                VisibilityFixtureContent(fixture: fixture, model: model, server: fixture.server)
                    .sheet(isPresented: $showLockedPhotos) {
                        ImmichLockedPhotosView(
                            session: model.immichLocked,
                            sceneID: ImmichLockedFixtureData.sceneID,
                            lockingSource: Self.opensVideoLockConfirmation
                                ? ImmichLockedFixtureData.key(ImmichVisibilityFixtureData.sourceID) : nil
                        ).task {
                            if Self.opensVideoLockConfirmation {
                                await openVideoLockConfirmation(fixture)
                            }
                        }
                    }
            } else {
                ProgressView("Fixture loading")
            }
        }.background(NativeScenePresentationAnchor(sceneID: ImmichLockedFixtureData.sceneID))
            .environment(\.dynamicTypeSize, CommandLine.arguments.contains("--large-text") ? .accessibility3 : .large)
            .onAppear {
                if CommandLine.arguments.contains("--large-text") {
                    // UIKit dialogs inherit the real accessibility size too;
                    // SwiftUI-only environment changes are insufficient evidence.
                    for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
                        for window in scene.windows {
                            window.traitOverrides.preferredContentSizeCategory = .accessibilityExtraLarge
                        }
                    }
                }
            }.onChange(of: phase) { _, value in
                let native: ProtectionScenePhase = value == .active ? .active : value == .inactive ? .inactive :
                    .background
                fixture?.model?.immichLocked.sceneChanged(sceneID: ImmichLockedFixtureData.sceneID, phase: native)
            }.task {
                do {
                    let kind = sourceKind()
                    let visibility = CommandLine.arguments.contains("--initially-locked") ? "locked" : "timeline"
                    let created = try ImmichVisibilityPhotoFixture(visibility: visibility, kind: kind)
                    if CommandLine.arguments.contains("--unsupported-write-server") {
                        created.server.serverVersion = .object([
                            "major": .number(3), "minor": .number(2), "patch": .number(4), "prerelease": .null,
                        ])
                    }
                    if CommandLine.arguments.contains("--lost-visibility-response") {
                        created.server.fault = .lostMutationReply
                    }
                    if CommandLine.arguments.contains("--selected-linked-after-mutation") {
                        created.server.configurationAfterMutation = .live
                    }
                    _ = try await created.start()
                    if CommandLine.arguments.contains("--reject-next-intent") {
                        created.persistFault = .nextIntentAfterApplied
                    }
                    // UI acceptance uses the actual native dialog, not an injected answer.
                    created.shell.immichVisibilityConfirmationEffect = nil
                    fixture = created
                } catch { print("IMMICH_VISIBILITY_FIXTURE_FAILED") }
            }
    }

    private func openVideoLockConfirmation(_ fixture: ImmichVisibilityPhotoFixture) async {
        do {
            try await fixture.settle {
                guard let window = NativeScenePresentationAnchors.shared.window(for: ImmichLockedFixtureData.sceneID),
                      let sheet = window.rootViewController?.presentedViewController else { return false }
                return sheet.viewIfLoaded?.window === window && !sheet.isBeingPresented
                    && sheet.transitionCoordinator == nil
            }
            try await fixture.open()
        } catch { print("IMMICH_VIDEO_LOCK_CONFIRMATION_FIXTURE_FAILED") }
    }

    private func sourceKind() -> ImmichVisibilityFixtureServer.SourceKind {
        if CommandLine.arguments.contains("--selected-video-source") {
            return .video
        }
        if CommandLine.arguments.contains("--stacked-source") {
            return .stacked
        }
        if CommandLine.arguments.contains("--unknown-stack-source") {
            return .unknownStack
        }
        return CommandLine.arguments.contains("--unsupported-live") ? .live : .image
    }
}

@MainActor private struct VisibilityFixtureContent: View {
    @ObservedObject var fixture: ImmichVisibilityPhotoFixture
    @ObservedObject var model: LibraryModel
    @ObservedObject var server: ImmichVisibilityFixtureServer

    var body: some View {
        VStack {
            GalleryView(model: model, sceneID: ImmichLockedFixtureData.sceneID)
                .environment(\.protectionSceneID, ImmichLockedFixtureData.sceneID)
            HStack {
                Text("kind=\(server.record["type"].string ?? "unknown")")
                    .accessibilityIdentifier("visibilityFixtureKind")
                Text("writes=\(fixture.writes)").accessibilityIdentifier("visibilityFixtureWrites")
                Text("attempts=\(server.mutationAttempts)").accessibilityIdentifier("visibilityFixtureAttempts")
                Text("mutations=\(server.mutations)").accessibilityIdentifier("visibilityFixtureMutations")
                Text("source=\(server.record["visibility"].string ?? "unknown")")
                    .accessibilityIdentifier("visibilityFixtureSource")
            }.font(.caption2)
            HStack {
                Text("logins=\(server.logins)").accessibilityIdentifier("visibilityFixtureLogins")
                Text("pins=\(server.pinSubmissions)").accessibilityIdentifier("visibilityFixturePINs")
                Text("confirmations=\(fixture.confirmationRequests)")
                    .accessibilityIdentifier("visibilityFixtureConfirmations")
            }.font(.caption2)
        }
    }
}
