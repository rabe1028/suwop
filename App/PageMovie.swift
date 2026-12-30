import AVFoundation
import Foundation
import Photos
import SuwopShell

struct PageSource {
    let content: PageContent
    /// The copies that were read when these are not the one on screen.
    var keys: [AssetKey] = []
    var discard: @MainActor () -> Void = {}
}

extension LibraryModel {
    typealias MovieSource = @MainActor (LibraryModel, PageMedia, @escaping PagePlayback.Progress) async throws
        -> PageSource

    /// Only photos that the catalog shows as ordinary ones play inside of their page.
    func pageMedia(_ photo: UnifiedPhoto, id: Int64) -> PageMedia? {
        guard let source = displayedSource(photo), !isReadOnly(source.key),
              let kind = playbackKind(photo) else { return nil }
        return PageMedia(
            photo: id,
            key: source.key,
            members: photo.assets.map(\.key),
            identifier: previewIdentifier(photo),
            kind: kind
        )
    }

    func pageMovie(
        _ media: PageMedia,
        progress: @escaping PagePlayback.Progress,
        from read: MovieSource = LibraryModel.readShellMovie
    ) async throws -> PageMovie {
        let key = media.key
        guard !isReadOnly(key) else { throw CancellationError() }
        let context = shell?.beginWorkflow()
        let generation = thumbnailGeneration
        let revision = try await validateImageRevision(self, key, context, nil)
        let source = try await read(self, media, progress)
        do {
            _ = try await validateImageRevision(self, key, context, revision)
            try Task.checkCancellation()
        } catch {
            source.discard()
            throw error
        }
        let keys = [key] + source.keys
        let isPermitted: @MainActor () -> Bool = { [weak self] in
            guard let self, generation == thumbnailGeneration, !keys.contains(where: isReadOnly) else { return false }
            return context?.permits(sourceKeys: keys) != false
        }
        let isCurrent: @MainActor () async -> Bool = { [weak self] in
            guard let self, isPermitted() else { return false }
            return await (try? validateImageRevision(self, key, context, revision)) != nil
        }
        return PageMovie(
            content: source.content, isPermitted: isPermitted, isCurrent: isCurrent, discard: source.discard
        )
    }

    static func readShellMovie(
        _ model: LibraryModel, _ media: PageMedia, _ progress: @escaping PagePlayback.Progress
    ) async throws -> PageSource {
        guard let shell = model.shell else { throw SuwopError("入出力が利用できません。") }
        if media.key.provider == .apple {
            let content = try await shell.appleStore(scope: media.key.scope).movie(media.key, progress: progress)
            return PageSource(content: content)
        }
        let originals = try await model.pageOriginals(media, progress: progress)
        do {
            return try await PageSource(
                content: originals.content(), keys: originals.sources, discard: originals.discard
            )
        } catch {
            originals.discard()
            throw error
        }
    }
}

extension ApplePhotosStore {
    /// The current version, with the edits, the slow motion and the Live Photo effect that Apple Photos shows.
    func movie(_ key: AssetKey, progress: @escaping PagePlayback.Progress) async throws -> PageContent {
        let motion = try await motion(key)
        let report: @Sendable (Double) -> Void = { fraction in Task { @MainActor in progress(fraction) } }
        if motion == .live {
            return try await .live(Self.livePhoto(key.assetID, progress: report))
        }
        guard motion.isMovie else { throw SuwopError("この写真には再生できる動きがありません。") }
        return try await .movie(Self.playerItem(key.assetID, progress: report), repeats: motion.repeats)
    }

    /// As large as the previews. A Live Photo never moves in more detail than its video has.
    private nonisolated static let liveEdge: CGFloat = 2048

    @concurrent private nonisolated static func livePhoto(
        _ identifier: String, progress: @escaping @Sendable (Double) -> Void
    ) async throws -> PHLivePhoto {
        let asset = try fetch(identifier)
        let options = PHLivePhotoRequestOptions()
        options.isNetworkAccessAllowed = true
        options.deliveryMode = .highQualityFormat
        options.progressHandler = { @Sendable fraction, _, _, _ in progress(fraction) }
        let gate = CallbackGate<PHLivePhoto> { PHImageManager.default().cancelImageRequest($0) }
        let photo = try await withTaskCancellationHandler {
            try Task.checkCancellation()
            return try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<
                PHLivePhoto, Error
            >) in
                gate.install(continuation)
                gate.setRequest(PHImageManager.default().requestLivePhoto(
                    for: asset,
                    targetSize: CGSize(width: liveEdge, height: liveEdge),
                    contentMode: .aspectFit,
                    options: options
                ) { @Sendable photo, info in
                    if (info?[PHImageResultIsDegradedKey] as? Bool) == true {
                        return
                    }
                    gate.finish(photo.map(Result.success) ?? .failure(unavailable(info)))
                })
            }
        } onCancel: { gate.cancel() }
        _ = try fetch(identifier)
        return photo
    }

    @concurrent private nonisolated static func playerItem(
        _ identifier: String, progress: @escaping @Sendable (Double) -> Void
    ) async throws -> AVPlayerItem {
        let asset = try fetch(identifier)
        let options = PHVideoRequestOptions()
        options.isNetworkAccessAllowed = true
        options.progressHandler = { @Sendable fraction, _, _, _ in progress(fraction) }
        let gate = CallbackGate<AVPlayerItem> { PHImageManager.default().cancelImageRequest($0) }
        let item = try await withTaskCancellationHandler {
            try Task.checkCancellation()
            return try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<
                AVPlayerItem, Error
            >) in
                gate.install(continuation)
                gate.setRequest(PHImageManager.default().requestPlayerItem(
                    forVideo: asset, options: options
                ) { @Sendable item, info in
                    gate.finish(item.map(Result.success) ?? .failure(unavailable(info)))
                })
            }
        } onCancel: { gate.cancel() }
        _ = try fetch(identifier)
        return item
    }

    private nonisolated static func unavailable(_ info: [AnyHashable: Any]?) -> any Error {
        let error = PreviewLoadError.photoLibrary(info?[PHImageErrorKey] as? Error)
        return error is CancellationError ? error : SuwopError(
            "Apple の写真ライブラリから動画を取得できませんでした。通信状態を確認してから再試行してください。"
        )
    }
}
