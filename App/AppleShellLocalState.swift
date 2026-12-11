import Foundation
import SuwopShell

extension AppleShell {
    func requiredString(_ data: JSONValue, _ key: String) throws -> String {
        guard let value = data[key].string else { throw SuwopError("入出力要求に \(key) がありません。") }
        return value
    }

    func stateEffect(_ type: AppleShellRoute.State, data: JSONValue) async throws -> JSONValue {
        switch type {
        case .readState:
            return try await localStore.read()
        case .readStateVersioned:
            return try await localStore.readVersioned()
        case .persistIfCurrent:
            let written = try await localStore.persistIfCurrent(
                revision: requiredString(data, "revision"),
                state: data["state"]
            )
            if written {
                catalogChanged?()
            }
            return .bool(written)
        case .persist:
            try await localStore.persist(data)
            catalogChanged?()
            return .null
        }
    }
}
