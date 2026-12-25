import Foundation
import Photos
import SuwopShell

extension ApplePhotosStore {
    /// Run fetches off the UI actor. Read one resource at a time, and yield
    /// between assets even if an entire page happens to be resident.
    nonisolated static func fingerprints(
        _ keys: [AssetKey],
        network: Bool,
        expected: String? = nil
    ) async throws -> JSONValue {
        let started = ContinuousClock.now
        var assets: [StoredAsset] = []
        var visited = 0
        var cloud = 0
        var failure = 0
        var deferred = false
        for key in keys {
            try Task.checkCancellation()
            do {
                try await assets.append(fingerprint(key, network: network, expected: expected))
            } catch CloudIndexWindow.Hold.oversized {
                deferred = true
            } catch let hold as CloudIndexWindow.Hold {
                // Admission failed before any PhotoKit read. Tell the scoped
                // journal to refund this attempt, preserving its retry limit.
                if expected != nil, keys.count == 1 {
                    return .object(["held": .bool(true), "visited": .number(0), "assets": .array([])])
                }
                throw hold
            } catch let error as NSError {
                let required = PHPhotosError.Code.networkAccessRequired.rawValue
                if error.domain == PHPhotosErrorDomain, error.code == required {
                    cloud += 1
                } else {
                    failure = error.code
                }
            }
            try Task.checkCancellation()
            visited += 1
            if visited == keys.count || started.duration(to: .now) >= .seconds(3) {
                break
            }
            try await Task.sleep(for: .milliseconds(40))
        }
        return try .object([
            "deferred": .bool(deferred),
            "visited": .number(Double(visited)), "assets": .from(assets),
            "cloud": .number(Double(cloud)), "failure": .number(Double(failure)),
        ])
    }

    private nonisolated static func fingerprint(
        _ key: AssetKey,
        network: Bool,
        expected: String?
    ) async throws -> StoredAsset {
        let asset = try fetch(key.assetID)
        let status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        let full = status == .authorized
        guard full || status == .limited else { throw CancellationError() }
        var record = try describe(asset, scope: key.scope, fullAccess: full)
        if let expected {
            guard full, !asset.isHidden, record.revision == expected else { throw CancellationError() }
        }
        let resources = PHAssetResource.assetResources(for: asset)
        guard record.inventoryComplete, record.resources.count == resources.count else { throw CancellationError() }
        let originals = resources.indices.filter { record.resources[$0].role.isOriginal }
        if network, let window = CloudIndexWindow.current {
            try await window.admit(originals.map { resources[$0].dataSize })
        }
        for index in originals {
            let resource = resources[index]
            try Task.checkCancellation()
            let result = try await retryCloudRead(network: network) {
                try await readOriginal(resource, network: network)
            }
            record.resources[index].sha1 = result.sha1
            record.resources[index].bytes = result.bytes
        }
        let after = try describe(fetch(key.assetID), scope: key.scope, fullAccess: full)
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == status,
              record.revision == after.revision else { throw CancellationError() }
        return record
    }

    /// One retry of the failed resource only. Each attempt starts a fresh
    /// stream so bytes from an interrupted transfer never enter the new hash.
    nonisolated static func retryCloudRead<Value>(
        network: Bool, delay: Duration = .seconds(2), read: () async throws -> Value
    ) async throws -> Value {
        try Task.checkCancellation()
        do {
            return try await read()
        } catch {
            let cause = error as NSError
            guard network, cause.domain == PHPhotosErrorDomain,
                  cause.code == PHPhotosError.Code.networkError.rawValue else { throw error }
            try await Task.sleep(for: delay)
            try Task.checkCancellation()
            return try await read()
        }
    }

    private nonisolated static func readOriginal(
        _ resource: PHAssetResource, network: Bool
    ) async throws -> OriginalFingerprint {
        let gate = try FingerprintRequest { PHAssetResourceManager.default().cancelDataRequest($0) }
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = network
        return try await withTaskCancellationHandler {
            try Task.checkCancellation()
            return try await withCheckedThrowingContinuation { continuation in
                gate.install(continuation)
                let id = PHAssetResourceManager.default().requestData(
                    for: resource,
                    options: options,
                    dataReceivedHandler: gate.receivedData,
                    completionHandler: gate.completed
                )
                gate.setRequest(id)
            }
        } onCancel: { gate.cancel() }
    }
}
