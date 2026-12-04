import Foundation
import Photos
import SuwopShell

extension ApplePhotosStore {
    func setFavorite(_ expected: [AppleFavoriteWitness], value: Bool) async throws -> [StoredAsset] {
        for item in expected {
            try validate(item.key)
        }
        try Task.checkCancellation()
        let scope = scope
        try await Self.performWitnessedChange {
            guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
                throw SuwopError("お気に入りの変更には写真ライブラリへのフルアクセスが必要です。")
            }
            let assets = expected.compactMap { try? Self.fetch($0.key.assetID) }
            let observed = try assets.map { try Self.describe($0, scope: scope, fullAccess: true) }
            return try (assets, .object([
                "type": .string("favorite"),
                "expected": .from(expected),
                "observed": .from(observed),
            ]))
        } apply: { assets in
            guard assets.allSatisfy({ $0.canPerform(.properties) }) else {
                throw SuwopError("この写真のお気に入りは変更できません。")
            }
            for asset in assets {
                PHAssetChangeRequest(for: asset).isFavorite = value
            }
        } submit: { changes, completion in
            PHPhotoLibrary.shared().performChanges(changes, completionHandler: completion)
        }
        return try expected.map { try Self.describe(Self.fetch($0.key.assetID), scope: scope, fullAccess: true) }
    }

    nonisolated static func performWitnessedChange<Prepared>(
        prepare: @escaping @Sendable () throws -> (Prepared, JSONValue),
        apply: @escaping @Sendable (Prepared) throws -> Void,
        submit: @Sendable (
            @escaping @Sendable () -> Void, @escaping @Sendable (Bool, Error?) -> Void
        ) -> Void
    ) async throws {
        let result: Result<Void, Error> = try await NativeChange.perform {
            Result {
                let (prepared, check) = try prepare()
                _ = try CoreBridge.utility(24, input: check)
                try apply(prepared)
            }
        } submit: { changes, completion in
            submit(changes, completion)
        }
        try result.get()
    }
}
