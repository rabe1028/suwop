import AVFoundation
import Foundation
import Photos
import SuwopShell

extension LibraryModel {
    typealias MovieSource = @MainActor (LibraryModel, PageMedia, @escaping PagePlayback.Progress) async throws
        -> AVPlayerItem

    /// Only photos that the catalog shows as ordinary ones play inside of their page.
    func pageMedia(_ photo: UnifiedPhoto, id: Int64) -> PageMedia? {
        guard let source = displayedSource(photo), !isReadOnly(source.key), source.key.provider == .apple,
              let kind = playbackKind(photo), kind == .video else { return nil }
        return PageMedia(photo: id, key: source.key, identifier: previewIdentifier(photo), kind: kind)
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
        let item = try await read(self, media, progress)
        _ = try await validateImageRevision(self, key, context, revision)
        try Task.checkCancellation()
        let isPermitted: @MainActor () -> Bool = { [weak self] in
            guard let self, generation == thumbnailGeneration, !isReadOnly(key) else { return false }
            return context?.permits(sourceKeys: [key]) != false
        }
        return PageMovie(item: item, isPermitted: isPermitted) { [weak self] in
            guard let self, isPermitted() else { return false }
            return await (try? validateImageRevision(self, key, context, revision)) != nil
        }
    }

    static func readShellMovie(
        _ model: LibraryModel, _ media: PageMedia, _ progress: @escaping PagePlayback.Progress
    ) async throws -> AVPlayerItem {
        guard let shell = model.shell else { throw SuwopError("入出力が利用できません。") }
        return try await shell.appleStore(scope: media.key.scope).movie(media.key, progress: progress)
    }
}

extension ApplePhotosStore {
    /// The current version, with the edits and the slow motion that Apple Photos shows.
    func movie(_ key: AssetKey, progress: @escaping PagePlayback.Progress) async throws -> AVPlayerItem {
        try validate(key)
        return try await Self.playerItem(key.assetID) { fraction in Task { @MainActor in progress(fraction) } }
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
            "Apple の写真ライブラリからこの動画を取得できませんでした。通信状態を確認してから再試行してください。"
        )
    }
}
