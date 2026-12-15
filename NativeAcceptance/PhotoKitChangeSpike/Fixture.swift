import CoreImage
import Foundation
import os
import Photos

enum ProbeError: Error {
    case missing, image, footprint
}

private func jpeg(_ color: CIColor) throws -> Data {
    let image = CIImage(color: color).cropped(to: CGRect(x: 0, y: 0, width: 640, height: 480))
    guard let data = CIContext().jpegRepresentation(of: image, colorSpace: CGColorSpaceCreateDeviceRGB()) else {
        throw ProbeError.image
    }
    return data
}

private func create(_ request: @escaping @Sendable () -> PHObjectPlaceholder?) throws -> String {
    let id = OSAllocatedUnfairLock(initialState: String?.none)
    try PHPhotoLibrary.shared().performChangesAndWait {
        let placeholder = request()
        id.withLock { $0 = placeholder?.localIdentifier }
    }
    guard let result = id.withLock({ $0 }) else { throw ProbeError.missing }
    return result
}

private func edit(_ asset: PHAsset) async throws {
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
        asset.requestContentEditingInput(with: nil) { @Sendable input, _ in
            do {
                guard let input else { throw ProbeError.missing }
                let output = PHContentEditingOutput(contentEditingInput: input)
                output.adjustmentData = PHAdjustmentData(
                    formatIdentifier: "jp.rabe1028.suwop.spike",
                    formatVersion: "1",
                    data: Data("green".utf8)
                )
                try jpeg(.green).write(to: output.renderedContentURL)
                PHPhotoLibrary.shared().performChanges {
                    PHAssetChangeRequest(for: asset).contentEditingOutput = output
                } completionHandler: { _, error in
                    if let error {
                        continuation.resume(throwing: error)
                    } else {
                        continuation.resume()
                    }
                }
            } catch { continuation.resume(throwing: error) }
        }
    }
}

private func assetForID(_ id: String) throws -> PHAsset {
    let options = PHFetchOptions()
    options.includeHiddenAssets = true
    guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [id], options: options).firstObject else {
        throw ProbeError.missing
    }
    return asset
}

private func albumForID(_ id: String) throws -> PHAssetCollection {
    guard let album = PHAssetCollection.fetchAssetCollections(withLocalIdentifiers: [id], options: nil).firstObject
    else {
        throw ProbeError.missing
    }
    return album
}

final class Fixture {
    private let signals: Signals
    private var assetID: String?
    private var albumID: String?
    private var retained: PHAsset?
    private var observations: [Observation] = []

    init(_ signals: Signals) {
        self.signals = signals
    }

    private func measure(_ name: String, _ body: () async throws -> Void) async {
        let window = Window()
        var issue: String?
        do { try await body() } catch { issue = failure(error) }
        let completed = ProcessInfo.processInfo.systemUptime
        try? await Task.sleep(for: .seconds(3))
        observations.append(Observation(name, window, signals, completed: completed, error: issue))
    }

    private func change(_ name: String, _ action: @escaping @Sendable (PHAssetChangeRequest) -> Void) async {
        await measure(name) {
            guard let assetID else { throw ProbeError.missing }
            let asset = (try? assetForID(assetID)) ?? retained
            guard let asset else { throw ProbeError.missing }
            retained = asset
            try PHPhotoLibrary.shared().performChangesAndWait {
                action(PHAssetChangeRequest(for: asset))
            }
        }
    }

    private func membership(_ id: String, add: Bool) async {
        await measure(add ? "albumAdd" : "albumRemove") {
            guard let albumID else { throw ProbeError.missing }
            let album = try albumForID(albumID)
            let asset = try assetForID(id)
            let requested = OSAllocatedUnfairLock(initialState: false)
            try PHPhotoLibrary.shared().performChangesAndWait {
                guard let request = PHAssetCollectionChangeRequest(for: album) else { return }
                if add {
                    request.addAssets([asset] as NSArray)
                } else {
                    request.removeAssets([asset] as NSArray)
                }
                requested.withLock { $0 = true }
            }
            guard requested.withLock({ $0 }) else { throw ProbeError.missing }
        }
    }

    func run() async -> Script {
        let tag = "Suwop-Spike-" + UUID().uuidString
        await measure("insert") {
            let data = try jpeg(.blue)
            assetID = try create {
                let request = PHAssetCreationRequest.forAsset()
                let options = PHAssetResourceCreationOptions()
                options.originalFilename = tag + ".jpg"
                request.addResource(with: .photo, data: data, options: options)
                return request.placeholderForCreatedAsset
            }
        }
        if let assetID {
            await measure("edit") { try await edit(assetForID(assetID)) }
            await change("favorite") { $0.isFavorite = true }
            await change("unfavorite") { $0.isFavorite = false }
            await measure("albumCreate") {
                albumID = try create {
                    PHAssetCollectionChangeRequest.creationRequestForAssetCollection(withTitle: tag)
                        .placeholderForCreatedAssetCollection
                }
            }
            if albumID != nil {
                await membership(assetID, add: true)
                await membership(assetID, add: false)
            }
            await change("hide") { $0.isHidden = true }
            await change("unhide") { $0.isHidden = false }
        }
        if let albumID {
            await measure("albumDelete") {
                let album = try albumForID(albumID)
                try PHPhotoLibrary.shared().performChangesAndWait {
                    PHAssetCollectionChangeRequest.deleteAssetCollections([album] as NSArray)
                }
            }
        }
        if let assetID {
            await measure("delete") {
                guard let asset = (try? assetForID(assetID)) ?? retained else { throw ProbeError.missing }
                try PHPhotoLibrary.shared().performChangesAndWait {
                    PHAssetChangeRequest.deleteAssets([asset] as NSArray)
                }
            }
        }
        return Script(asset: assetID.map(fingerprint), album: albumID.map(fingerprint), observations: observations)
    }
}

struct Script: Codable {
    let asset: String?
    let album: String?
    let observations: [Observation]
}
