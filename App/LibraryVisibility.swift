import Foundation
import SuwopShell

extension LibraryModel {
    /// Selection only narrows the Rust-provided physical targets.
    func visibilityHideKeys(in selection: Set<AssetKey>) -> [AssetKey] {
        appleVisibilityHideKeys.filter { selection.contains($0) }
    }

    func hideOnApple(_ keys: [AssetKey], presentHistory: (@MainActor () -> Void)? = nil) {
        let id = UUID().uuidString
        do {
            let event: [String: JSONValue] = try [
                "type": .string("hideApple"),
                "keys": .from(keys),
                "id": .string(id),
            ]
            sendHide(event, id: id, presentHistory: presentHistory)
        } catch { errorMessage = error.userFacingMessage }
    }

    func sendHide(_ event: [String: JSONValue], id: String, presentHistory: (@MainActor () -> Void)? = nil) {
        send(event) { [weak self] success in
            self?.refreshAfterAppleVisibility()
            Task { [weak self] in
                guard let self else { return }
                await readHistory(.appleVisibility)
                guard !success || appleVisibilityOperations.first(where: { $0.id == id })?.outcome == .unknown
                else { return }
                if let presentHistory {
                    presentHistory()
                } else {
                    showAppleVisibility = true
                }
            }
        }
    }

    func inspectAppleVisibility(_ operation: AppleVisibilitySummary) {
        send([
            "type": .string("inspectAppleVisibility"),
            "recordID": .string(operation.id),
        ]) { [weak self] _ in self?.refreshAfterAppleVisibility() }
    }

    func unhideOnApple(_ operation: AppleVisibilitySummary) {
        send([
            "type": .string("unhideApple"),
            "recordID": .string(operation.id),
            "id": .string(UUID().uuidString),
        ]) { [weak self] _ in self?.refreshAfterAppleVisibility() }
    }
}
