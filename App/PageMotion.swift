import Foundation
import Photos
import SuwopShell

/// How Apple Photos presents a photo that moves, after its edits.
enum PageMotion: Equatable {
    case still, video, live, loop, bounce, longExposure

    init(_ style: PHAsset.PlaybackStyle, _ variation: PHAsset.PlaybackVariation) {
        switch (style, variation) {
        case (.video, _): self = .video
        case (.livePhoto, _): self = .live
        case (.videoLooping, .mirror): self = .bounce
        case (.videoLooping, _): self = .loop
        case (_, .longExposure): self = .longExposure
        default: self = .still
        }
    }

    /// Only Apple Photos turns a Live Photo into something else.
    init?(known media: PageMedia) {
        switch (media.kind, media.key.provider) {
        case (.video, _): self = .video
        case (.live, .apple): return nil
        case (.live, _): self = .live
        }
    }

    var isMovie: Bool {
        self == .video || repeats
    }

    var repeats: Bool {
        self == .loop || self == .bounce
    }

    var badge: (title: String, symbol: String)? {
        switch self {
        case .still, .video: nil
        case .live: ("LIVE", "livephoto")
        case .loop: ("ループ", "infinity")
        case .bounce: ("バウンス", "arrow.left.arrow.right")
        case .longExposure: ("長時間露光", "livephoto")
        }
    }
}

extension LibraryModel {
    typealias MotionSource = @MainActor (LibraryModel, AssetKey) async throws -> PageMotion

    func pageMotion(
        _ media: PageMedia, from read: MotionSource = LibraryModel.readShellMotion
    ) async throws -> PageMotion {
        guard !isReadOnly(media.key) else { throw CancellationError() }
        if let known = PageMotion(known: media) {
            return known
        }
        let context = shell?.beginWorkflow()
        let revision = try await validateImageRevision(self, media.key, context, nil)
        let motion = try await read(self, media.key)
        _ = try await validateImageRevision(self, media.key, context, revision)
        try Task.checkCancellation()
        return motion
    }

    static func readShellMotion(_ model: LibraryModel, _ key: AssetKey) async throws -> PageMotion {
        guard let shell = model.shell else { throw SuwopError("入出力が利用できません。") }
        return try await shell.appleStore(scope: key.scope).motion(key)
    }
}

extension ApplePhotosStore {
    func motion(_ key: AssetKey) async throws -> PageMotion {
        try validate(key)
        return try await Self.motion(key.assetID)
    }

    @concurrent private nonisolated static func motion(_ identifier: String) async throws -> PageMotion {
        try PageMotion(fetch(identifier))
    }
}

extension PageMotion {
    init(_ asset: PHAsset) {
        self.init(asset.playbackStyle, asset.playbackVariation)
    }
}
