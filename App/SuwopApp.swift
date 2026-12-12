import SuwopShell
import SwiftUI

@main @MainActor struct SuwopApp: App {
    @StateObject private var model: LibraryModel

    init() {
        // Created here rather than lazily so a launch for background analysis, which has no
        // scene, still owns the library.
        let model = LibraryModel()
        _model = StateObject(wrappedValue: model)
        #if os(iOS)
            BackgroundAnalysis.register(library: model)
        #endif
    }

    var body: some Scene {
        WindowGroup {
            LibrarySceneRoot(model: model)
        }
    }
}

private struct LibrarySceneRoot: View {
    @ObservedObject var model: LibraryModel
    @Environment(\.scenePhase) private var phase
    @State private var wasBackgrounded = false
    @State private var sceneID = UUID().uuidString

    var body: some View {
        GalleryView(model: model, sceneID: sceneID)
            .environment(\.protectionSceneID, sceneID)
            .background(NativeScenePresentationAnchor(sceneID: sceneID))
            .task { model.start() }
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
            .onChange(of: model.runtimeSceneEpoch) { _, _ in registerRuntimeScene() }
            .onChange(of: model.semanticSearch != nil) { _, ready in
                if ready {
                    model.semanticSearch?.scene(id: sceneID, active: phase == .active)
                }
            }
            .onDisappear {
                model.semanticSearch?.scene(id: sceneID, active: false)
                model.protection.close(sceneID: sceneID)
                model.immichLocked.close(sceneID: sceneID)
                model.immichArchive.close(sceneID: sceneID)
                model.ordinarySelected.close(sceneID: sceneID)
                model.ordinaryLivePairImages.close(sceneID: sceneID)
            }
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
