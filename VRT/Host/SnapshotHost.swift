import SwiftUI

/// The real screens are compiled into this test-only host. It never opens a photo library.
@main @MainActor struct SnapshotHost: App {
    init() {
        VRTFixtureRoot.applyAnimationPolicy()
        VRTFixtureRoot.forgetSettings()
    }

    var body: some Scene {
        WindowGroup {
            VRTFixtureRoot()
        }
    }
}

/// Rebuilds the whole fixture, with fresh view state, whenever a UI test opens a launch URL.
@MainActor private struct VRTFixtureRoot: View {
    @State private var nonce = VRTLaunch.nonce
    @State private var window: UIWindow?

    var body: some View {
        VRTFixture()
            .id(nonce)
            .background(WindowReader(window: $window))
            .overlay(alignment: .topLeading) {
                if nonce != "initial" {
                    Text(nonce)
                        .font(.system(size: 1))
                        .foregroundStyle(.clear)
                        .allowsHitTesting(false)
                        .accessibilityIdentifier(VRTLaunch.markerIdentifier)
                }
            }
            .onOpenURL { url in
                guard VRTLaunch.replace(from: url) else { return }
                resetProcessState()
                nonce = VRTLaunch.nonce
            }
    }

    static func applyAnimationPolicy() {
        // XCUITest waits for animations to settle after every interaction; without
        // them UI tests took 18.5% less time. Hosted snapshot tests set XCTest's
        // configuration variable and manage animations themselves.
        // `--ui-test-animations` keeps them for flows that UIKit only completes with
        // animations (a dismissed viewer once left its presenter shrunken and unhittable).
        let hostedTests = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
        if !hostedTests {
            UIView.setAnimationsEnabled(VRTLaunch.arguments.contains("--ui-test-animations"))
        }
    }

    static func forgetSettings() {
        for key in [
            "galleryDensity",
            RecentSearches.setting,
            RecentSearches.formerSetting,
            PhotoFraming.setting,
            AlbumsScreen.orderSetting,
        ] {
            UserDefaults.standard.removeObject(forKey: key)
        }
        SavedSearches.shared.searches.map(\.id).forEach(SavedSearches.shared.remove)
    }

    private func resetProcessState() {
        window?.endEditing(true)
        window?.rootViewController?.dismiss(animated: false)
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            scene.traitOverrides.remove(UITraitPreferredContentSizeCategory.self)
            for each in scene.windows {
                each.traitOverrides.remove(UITraitPreferredContentSizeCategory.self)
            }
            // The keyboard lives in system UIWindow subclasses of the same scene;
            // hiding every other window broke text input for all later fixtures.
            for added in scene.windows where added !== window && type(of: added) == UIWindow.self {
                added.isHidden = true
                added.rootViewController = nil
            }
        }
        Self.applyAnimationPolicy()
        Self.forgetSettings()
    }
}

private struct WindowReader: UIViewRepresentable {
    @Binding var window: UIWindow?

    func makeUIView(context _: Context) -> WindowReaderView {
        WindowReaderView { window = $0 }
    }

    func updateUIView(_: WindowReaderView, context _: Context) {}
}

private final class WindowReaderView: UIView {
    private let found: (UIWindow?) -> Void

    init(found: @escaping (UIWindow?) -> Void) {
        self.found = found
        super.init(frame: .zero)
        isUserInteractionEnabled = false
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        nil
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        found(window)
    }
}

@MainActor private struct VRTFixture: View {
    var body: some View {
        let arguments = VRTLaunch.arguments
        if arguments.contains("--library-fixture") {
            InteractiveLibraryHost()
                .environment(\.timelineRest, .seconds(arguments.contains("--timeline-stays") ? 60 : 1.5))
        } else if arguments.contains("--organization-people-fixture") {
            InteractiveOrganizationPeopleHost()
        } else if arguments.contains("--organization-fixture") {
            InteractiveOrganizationHost()
        } else if arguments.contains("--external-import-fixture") {
            InteractiveExternalImportHost()
        } else if arguments.contains("--metadata-parity-fixture") {
            InteractiveMetadataHost()
        } else if arguments.contains("--processing-fixture") {
            InteractiveProcessingHost()
        } else if arguments.contains("--private-media-cleanup-fixture") {
            InteractivePrivateMediaCleanupHost()
        } else if arguments.contains("--private-live-fixture") {
            InteractivePrivateLiveHost()
        } else if arguments.contains("--private-video-fixture") {
            InteractivePrivateVideoHost()
        } else if arguments.contains("--semantic-fixture") {
            InteractiveSemanticHost()
        } else if arguments.contains("--ordinary-selected-fixture") {
            InteractiveOrdinarySelectedHost()
        } else if arguments.contains("--archive-busy-fixture") {
            ImmichArchiveBusyHost()
        } else if arguments.contains("--archive-history-windows") {
            ImmichArchiveHistoryRecoveryHost()
        } else if arguments.contains("--immich-archive-fixture") {
            InteractiveImmichArchiveHost()
        } else if arguments.contains("--returned-live-pair-fixture") {
            InteractiveReturnedLivePairHost()
        } else if arguments.contains("--live-placement-cleanup-fixture") {
            InteractiveLivePlacementCleanupHost()
        } else if arguments.contains("--live-placement-history-fixture") {
            InteractiveLivePlacementHistoryHost()
        } else if arguments.contains("--immich-live-keep-confirmation-fixture") {
            InteractiveImmichLiveKeepHost()
        } else if arguments.contains("--immich-live-placement-confirmation-fixture") {
            InteractiveImmichLivePlacementHost()
        } else if arguments.contains("--immich-visibility-fixture") {
            InteractiveImmichVisibilityHost()
        } else if arguments.contains("--immich-locked-fixture") {
            InteractiveImmichLockedHost()
        } else if arguments.contains("--protected-fixture") {
            InteractiveProtectedPhotosHost()
        } else if arguments.contains("--editor-fixture") {
            InteractiveEditorHost()
        } else if arguments.contains("--copy-fixture") {
            InteractiveCopyHost()
        } else if arguments.contains("--visibility-fixture") {
            InteractiveVisibilityHost()
        } else if arguments.contains("--visibility-actions-fixture") {
            InteractiveVisibilityActionsHost()
        } else if arguments.contains("--trash-fixture") {
            InteractiveAppleTrashHost()
        } else {
            Color.clear
        }
    }
}
