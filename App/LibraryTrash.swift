import Foundation
import SuwopShell

extension LibraryModel {
    func trashBoth(_ photo: UnifiedPhoto) {
        do {
            try sendBothTrash([
                "type": .string("trashBoth"),
                "keys": .from(photo.assets.map(\.key)),
                "id": .string(UUID().uuidString),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    func sendImmichTrash(_ event: [String: JSONValue]) {
        send(event) { [weak self] _ in
            self?.refreshAfterImmichTrash()
        }
    }

    func sendBothTrash(_ event: [String: JSONValue]) {
        send(event) { [weak self] _ in
            self?.refreshAfterAppleTrash()
        }
    }

    func trashOnApple(_ photos: [UnifiedPhoto]) {
        let keys = Set(photos.flatMap { $0.assets.filter { $0.key.provider == .apple }.map(\.key) })
        do {
            try send([
                "type": .string("trashApple"),
                "keys": .from(Array(keys)),
                "id": .string(UUID().uuidString),
            ]) { [weak self] success in
                self?.refreshAfterAppleTrash()
                if !success {
                    self?.showAppleTrash = true
                }
            }
        } catch { errorMessage = error.userFacingMessage }
    }

    func resolveAppleTrash(_ operation: AppleTrashSummary) {
        send(["type": .string("resolveAppleTrash"), "id": .string(operation.id)])
    }

    func changeTrash(_ keys: [AssetKey], action: TrashAction) {
        do {
            try send([
                "type": .string("changeTrash"),
                "keys": .from(keys),
                "action": .string(action.rawValue),
                "id": .string(UUID().uuidString),
            ]) { [weak self] success in
                if success {
                    self?.refreshTrash()
                }
                self?.refreshAfterImmichTrash()
            }
        } catch { errorMessage = error.userFacingMessage }
    }

    func resolveTrash(_ operation: TrashOperation) {
        send(["type": .string("resolveTrash"), "id": .string(operation.id)]) { [weak self] success in
            if success {
                self?.refreshTrash()
                self?.refreshAfterAppleTrash()
            }
        }
    }

    func trashOnImmich(_ photos: [UnifiedPhoto]) {
        let keys = Set(photos.flatMap { $0.assets.filter { $0.key.provider == .immich }.map(\.key) })
        changeTrash(Array(keys), action: .trash)
    }
}
