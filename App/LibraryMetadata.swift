import Foundation
import SuwopShell

extension LibraryModel {
    func inspectMetadata(operationID: String) {
        send(["type": .string("inspectMetadata"), "operationID": .string(operationID)])
    }

    func editMetadata(_ target: MetadataTarget, edit: MetadataEdit, completion: @escaping @MainActor (Bool) -> Void) {
        do {
            try send([
                "type": .string("editMetadata"),
                "keys": .from(target.keys),
                "edit": .from(edit),
                "id": .string(UUID().uuidString),
            ], completion: completion)
        } catch {
            errorMessage = error.userFacingMessage
            completion(false)
        }
    }

    func readMetadata(_ target: MetadataTarget, completion: @escaping @MainActor (Bool) -> Void) {
        do {
            try send(["type": .string("readMetadata"), "keys": .from(target.keys)], completion: completion)
        } catch {
            errorMessage = error.userFacingMessage
            completion(false)
        }
    }

    func restoreMetadata(
        operationID: String, original: Bool, completion: @escaping @MainActor (Bool) -> Void = { _ in }
    ) {
        send([
            "type": .string("restoreMetadata"),
            "id": .string(UUID().uuidString),
            "operationID": .string(operationID),
            "original": .bool(original),
        ], completion: completion)
    }
}
