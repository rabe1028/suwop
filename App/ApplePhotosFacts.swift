import Foundation
import Photos
import SuwopShell

/// PhotoKit describes most kinds by subtype, the effect of a Live Photo by playback variation.
struct AppleMediaTraits {
    var subtypes: PHAssetMediaSubtype = []
    var playbackStyle: PHAsset.PlaybackStyle = .image
    var variation: PHAsset.PlaybackVariation = .none
    var belongsToBurst = false

    private static let subtypeKinds: [(PHAssetMediaSubtype, MediaKind)] = [
        (.photoScreenshot, .screenshots),
        (.photoPanorama, .panoramas),
        (.photoDepthEffect, .portraits),
        (.photoHDR, .hdr),
        (.photoAnimation, .animated),
        (.spatialMedia, .spatial),
        (.videoHighFrameRate, .slowMotion),
        (.videoTimelapse, .timeLapse),
        (.videoScreenRecording, .screenRecordings),
        (.videoCinematic, .cinematic),
    ]

    var kinds: [MediaKind] {
        Self.subtypeKinds.filter { subtypes.contains($0.0) }.map(\.1)
            + (belongsToBurst ? [.bursts] : [])
            + (variation == .longExposure ? [.longExposure] : [])
            + (loops ? [.looping] : [])
    }

    private var loops: Bool {
        variation == .autoloop || variation == .mirror || playbackStyle == .videoLooping
    }
}

extension AppleMediaTraits {
    init(_ asset: PHAsset) {
        self.init(
            subtypes: asset.mediaSubtypes,
            playbackStyle: asset.playbackStyle,
            variation: asset.playbackVariation,
            belongsToBurst: asset.burstIdentifier != nil
        )
    }
}

extension ApplePhotosStore {
    nonisolated static func metadata(of asset: PHAsset) -> AssetMetadata? {
        guard !asset.isHidden else { return nil }
        let extended = asset.extendedMetadata
        return AssetMetadata(
            addedAt: asset.addedDate,
            burstID: asset.burstIdentifier,
            caption: extended.caption ?? "",
            duration: asset.mediaType == .video ? asset.duration : nil,
            height: Int64(asset.pixelHeight),
            isEdited: asset.hasAdjustments,
            keywords: extended.keywords,
            kinds: AppleMediaTraits(asset).kinds,
            rating: Int64(asset.rating.rawValue),
            representsBurst: asset.burstIdentifier == nil ? nil : asset.representsBurst,
            width: Int64(asset.pixelWidth)
        )
    }

    /// PhotoKit reveals the front camera only by membership in the Selfies album.
    nonisolated static func selfies(among identifiers: [String]) -> Set<String> {
        guard !identifiers.isEmpty, let album = PHAssetCollection.fetchAssetCollections(
            with: .smartAlbum, subtype: .smartAlbumSelfPortraits, options: nil
        ).firstObject else { return [] }
        let options = AppleScanCursor.identifierOptions()
        options.predicate = NSPredicate(format: "localIdentifier IN %@", identifiers)
        let members = PHAsset.fetchAssets(in: album, options: options)
        return Set((0 ..< members.count).map { members.object(at: $0).localIdentifier })
    }
}

extension [AppleFacts] {
    func marking(selfies: Set<String>) -> Self {
        map { record in
            guard selfies.contains(record.asset.key.assetID) else { return record }
            var marked = record
            marked.metadata?.kinds.append(.selfies)
            return marked
        }
    }

    func markingSelfies() -> Self {
        let photos = filter { $0.metadata != nil && $0.metadata?.duration == nil }
        return marking(selfies: ApplePhotosStore.selfies(among: photos.map(\.asset.key.assetID)))
    }
}
