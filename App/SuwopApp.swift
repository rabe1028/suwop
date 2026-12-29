import SuwopShell
import SwiftUI

@main @MainActor struct SuwopApp: App {
    /// Own one model without invalidating the WindowGroup (and its
    /// AppKit menus) on each published snapshot. Views observe their inputs.
    @State private var model: LibraryModel

    init() {
        // Created here rather than lazily so a launch for background analysis, which has no
        // scene, still owns the library.
        let model = LibraryModel()
        _model = State(initialValue: model)
        #if os(iOS)
            BackgroundAnalysis.register(library: model)
        #endif
    }

    var body: some Scene {
        #if os(macOS)
            // The default frame name includes the private root type's address.
            // Use a stable group ID so each launch reuses its window records.
            WindowGroup(id: "library") {
                LibrarySceneRoot(model: model)
            }
            .commands { LibraryCommands() }
        #else
            WindowGroup {
                LibrarySceneRoot(model: model)
            }
            .commands { LibraryCommands() }
        #endif
    }
}

private struct LibrarySceneRoot: View {
    let model: LibraryModel
    @AppStorage("autoIndexApple") private var autoIndex = true
    @AppStorage("autoIndexCloud") private var network = false
    @Environment(\.scenePhase) private var phase
    @State private var wasBackgrounded = false
    @State private var sceneID = UUID().uuidString

    var body: some View {
        GalleryView(model: model, sceneID: sceneID)
            .environment(\.protectionSceneID, sceneID)
            .background(NativeScenePresentationAnchor(sceneID: sceneID))
            .task { model.start() }
            .onReceive(NotificationCenter.default.publisher(for: .NSSystemTimeZoneDidChange)) { _ in
                model.refreshAfterTimeZoneChange()
            }
            .task(id: visible) {
                if visible {
                    await model.copyWhileVisible()
                }
            }
            .onChange(of: phase, initial: true) { _, phase in
                if phase == .active {
                    model.sceneBecameActive(returningFromBackground: wasBackgrounded)
                    wasBackgrounded = false
                } else if phase == .background {
                    wasBackgrounded = true
                }
                model.semanticSearch?.scene(id: sceneID, active: phase == .active)
                registerRuntimeScene()
            }
            .onChange(of: [autoIndex, network, visible], initial: true) { _, _ in
                model.automaticIndex.scene(sceneID, active: autoIndex && visible, network: network, library: model)
            }
            .onReceive(model.$runtimeSceneEpoch.dropFirst()) { _ in registerRuntimeScene() }
            .onReceive(model.$semanticSearch.dropFirst()) { search in
                search?.scene(id: sceneID, active: phase == .active)
            }
            .onDisappear {
                model.automaticIndex.scene(sceneID, active: false, network: network, library: model)
                model.semanticSearch?.scene(id: sceneID, active: false)
                model.protection.close(sceneID: sceneID)
                model.immichLocked.close(sceneID: sceneID)
                model.immichArchive.close(sceneID: sceneID)
                model.ordinarySelected.close(sceneID: sceneID)
                model.ordinaryLivePairImages.close(sceneID: sceneID)
            }
    }

    private var visible: Bool {
        #if os(macOS)
            phase != .background
        #else
            phase == .active
        #endif
    }

    private func registerRuntimeScene() {
        let value: ProtectionScenePhase = switch phase {
        case .active: .active
        case .inactive: .inactive
        case .background: .background
        @unknown default: .background
        }
        model.protection.sceneChanged(sceneID: sceneID, phase: value)
        model.immichLocked.sceneChanged(sceneID: sceneID, phase: value)
        model.immichArchive.sceneChanged(sceneID: sceneID, phase: value)
        model.ordinarySelected.sceneChanged(sceneID: sceneID, phase: value)
        model.ordinaryLivePairImages.sceneChanged(sceneID: sceneID, phase: value)
    }
}
