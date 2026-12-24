import Foundation

extension AppleShell {
    func beginWorkflow(confirmationSceneID: String? = nil) -> ContentPresentationContext {
        presentationEpoch.beginWorkflow(confirmationSceneID: confirmationSceneID)
    }
}
