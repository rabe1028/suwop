import Foundation
import SuwopShell

extension LibraryModel {
    func choosePreview(_ photo: UnifiedPhoto, key: AssetKey, chosen: @escaping @MainActor (AssetKey) -> Void) {
        guard !isBusy, let runtime, let anchor = photo.assets.first?.key else { return }
        previewWork?.cancel()
        errorMessage = nil
        previewWork = Task {
            do {
                let snapshot = try await runtime.choosePreview(anchor: anchor, key: key)
                guard !Task.isCancelled else { return }
                publish(snapshot)
                if !snapshot.view.busy, snapshot.view.error == nil {
                    chosen(key)
                }
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.userFacingMessage
                }
            }
        }
    }

    static func cachedRaster(
        _: AssetKey, _ id: NSString, _ cache: NSCache<NSString, PlatformImage>
    ) -> PlatformImage? {
        cache.object(forKey: id)
    }

    func selectedPresentation(_ photo: UnifiedPhoto) -> OrdinarySelectedPresentation? {
        guard let key = displayedSource(photo)?.key else { return nil }
        return ordinarySelected.descriptor(for: key)
    }

    func pairedPresentation(_ photo: UnifiedPhoto) -> PairPresentation? {
        guard let key = displayedSource(photo)?.key else { return nil }
        return ordinaryLivePairImages.descriptor(for: key)
    }

    func isReadOnlyPresentation(_ photo: UnifiedPhoto) -> Bool {
        displayedSource(photo).map { isReadOnly($0.key) } ?? false
    }

    func isReadOnly(_ key: AssetKey) -> Bool {
        ordinarySelected.descriptor(for: key) != nil || ordinaryLivePairImages.descriptor(for: key) != nil
    }

    func configureImageCaches() {
        thumbnails.countLimit = 300
        thumbnails.totalCostLimit = 96 * 1024 * 1024
        previews.countLimit = 6
        previews.totalCostLimit = 96 * 1024 * 1024
    }

    func retireAppleDetail() {
        details.withdrawApple()
        objectWillChange.send()
    }

    func describeAgain() {
        if view?.busy == false, details.awaitsAppleCheck {
            details.appleWasChecked()
        }
    }

    func invalidateThumbnails() {
        thumbnailGeneration = UUID()
        thumbnails.removeAllObjects()
        previews.removeAllObjects()
        thumbnailLoads.cancelAll()
        previewLoads.cancelAll()
        embeddedLoads.cancelAll()
    }

    func preview(_ photo: UnifiedPhoto) async throws -> PlatformImage {
        guard let source = displayedSource(photo) else { throw CancellationError() }
        return try await ordinaryImage(source.key, id: previewIdentifier(photo) as NSString, preview: true)
    }

    func preview(_ ref: PreviewRef) async throws -> PlatformImage {
        try await ordinaryImage(ref.key, id: tileID(ref) as NSString, preview: true)
    }

    /// Not cached: one of these takes as much memory as all previews together.
    func detail(_ key: AssetKey) async throws -> PlatformImage {
        guard key.provider == .apple, !isReadOnly(key) else { throw CancellationError() }
        let context = shell?.beginWorkflow()
        let revision = try await validateOrdinary(key, context: context)
        let generation = thumbnailGeneration
        let image = try await displayReady(fetchDetail(self, key))
        _ = try await validateOrdinary(key, context: context, revision: revision)
        try Task.checkCancellation()
        guard generation == thumbnailGeneration, !isReadOnly(key) else { throw CancellationError() }
        return image
    }

    func preparePreviews(_ refs: [PreviewRef]) {
        let ordinary = refs.filter {
            ordinarySelected.descriptor(for: $0.key) == nil && ordinaryLivePairImages.descriptor(for: $0.key) == nil
        }
        previewLoads.want(Set(ordinary.map { tileID($0) as NSString }), owner: "viewer")
        for ref in ordinary {
            let id = tileID(ref) as NSString
            if previews.object(forKey: id) == nil {
                previewLoads.prefetch(id) { [weak self] in
                    _ = try await self?.validatedImage(ref.key, id: id, preview: true, fetch: true)
                }
            }
        }
    }

    func cachedThumbnail(_ photo: UnifiedPhoto) async -> PlatformImage? {
        guard let source = displayedSource(photo), let id = info(photo)?.id,
              let ref = try? await query?.tiles(.init(ids: [id])).tiles.first?.preview,
              ref.key == source.key else { return nil }
        return try? await validatedImage(
            source.key,
            id: tileID(ref) as NSString,
            preview: false,
            fetch: false
        )
    }

    /// Only Apple Photos crops a thumbnail. The servers always send the whole photo.
    func tileID(_ ref: PreviewRef, framing: PhotoFraming = .current) -> String {
        let revision = shell?.presentationEpoch.revision(for: ref.key) ?? 0
        let id = "\(thumbnailGeneration)|\(revision)|\(ref.cacheId)"
        return framing == .whole && ref.key.provider == .apple ? id + "|whole" : id
    }

    func thumbnail(_ ref: PreviewRef, framing: PhotoFraming = .current) async throws -> PlatformImage {
        let id = tileID(ref, framing: framing) as NSString
        return try await ordinaryImage(ref.key, id: id, preview: false, framing: framing)
    }

    func precache(_ refs: [PreviewRef], start: Bool) {
        guard let first = refs.first else { return }
        let owner = first.key.id + "|" + first.cacheId
        guard start else {
            thumbnailLoads.release(owner: owner)
            return
        }
        let ordinary = refs.filter {
            ordinarySelected.descriptor(for: $0.key) == nil && ordinaryLivePairImages.descriptor(for: $0.key) == nil
        }
        let framing = PhotoFraming.current
        thumbnailLoads.want(Set(ordinary.map { tileID($0, framing: framing) as NSString }), owner: owner)
        for ref in ordinary {
            let id = tileID(ref, framing: framing) as NSString
            if thumbnails.object(forKey: id) == nil {
                thumbnailLoads.prefetch(id) { [weak self] in
                    _ = try await self?.validatedImage(ref.key, id: id, preview: false, framing: framing, fetch: true)
                }
            }
        }
    }

    private func ordinaryImage(
        _ key: AssetKey, id: NSString, preview: Bool, framing: PhotoFraming = .square
    ) async throws -> PlatformImage {
        do {
            let image = try await fetchOrdinaryImage(key, id: id, preview: preview, framing: framing)
            #if os(macOS)
                if preview {
                    LocalTelemetry.shared?.add(.previewRequests)
                }
            #endif
            return image
        } catch {
            #if os(macOS)
                if preview, !(error is CancellationError), !Task.isCancelled {
                    LocalTelemetry.shared?.add(.previewRequests)
                    LocalTelemetry.shared?.add(.previewFailures)
                    LocalTelemetry.shared?.log(.previewFailed)
                }
            #endif
            throw error
        }
    }

    private func fetchOrdinaryImage(
        _ key: AssetKey, id: NSString, preview: Bool, framing: PhotoFraming
    ) async throws -> PlatformImage {
        let span = PerformanceTrace.begin(preview ? .previewRequest : .thumbnailRequest)
        defer { PerformanceTrace.end(span) }
        if (preview ? previews : thumbnails).object(forKey: id) == nil {
            do {
                try await (preview ? previewLoads : thumbnailLoads).consume(id) { [weak self] in
                    _ = try await self?.validatedImage(key, id: id, preview: preview, framing: framing, fetch: true)
                }
            } catch PreviewLoadError.http(404) where key.provider == .immich {
                // Only a visible consumer can initiate a range read. Look-ahead never takes this path.
                try Task.checkCancellation()
                try await embeddedLoads.consume(id) { [weak self] in
                    _ = try await self?.validatedImage(key, id: id, preview: preview, fetch: true, embedded: true)
                }
            }
            try Task.checkCancellation()
        }
        return try await validatedImage(key, id: id, preview: preview, framing: framing, fetch: true)
    }

    private func validatedImage(
        _ key: AssetKey,
        id: NSString,
        preview: Bool,
        framing: PhotoFraming = .square,
        fetch: Bool,
        embedded: Bool = false
    ) async throws -> PlatformImage {
        let context = shell?.beginWorkflow()
        let revision = try await validateOrdinary(key, context: context)
        let generation = thumbnailGeneration
        let cache = preview ? previews : thumbnails
        let image: PlatformImage
        if let cached = cachedImage(key, id, cache) {
            image = cached
        } else if embedded {
            guard let shell,
                  let connection = view?.immichConnections.first(where: { $0.scope == key.scope })
            else { throw PreviewLoadError.missingConnection }
            image = try await shell.embeddedPreview(key, connection: connection, preview: preview)
        } else {
            guard fetch else { throw CancellationError() }
            image = try await displayReady(loadThumbnail(key, preview: preview, framing: framing))
        }
        _ = try await validateOrdinary(key, context: context, revision: revision)
        try Task.checkCancellation()
        guard generation == thumbnailGeneration else { throw CancellationError() }
        cache.setObject(image, forKey: id, cost: decodedCost(image))
        return image
    }

    /// Decodes off the main thread so a prefetched raster does not stall its first frame.
    private func displayReady(_ image: PlatformImage) async -> PlatformImage {
        #if os(iOS)
            // UIKit never answers for an empty picture, so its load would not end.
            image.size == .zero ? image : await image.byPreparingForDisplay() ?? image
        #else
            image
        #endif
    }

    private func decodedCost(_ image: PlatformImage) -> Int {
        #if os(iOS)
            let scale = image.scale
        #else
            let scale: CGFloat = 1
        #endif
        return max(1, Int(image.size.width * image.size.height * scale * scale * 4))
    }

    private func validateOrdinary(
        _ key: AssetKey,
        context: ContentPresentationContext?,
        revision: String? = nil
    ) async throws -> String? {
        let span = PerformanceTrace.begin(.imageAuthority)
        defer { PerformanceTrace.end(span) }
        return try await validateImageRevision(self, key, context, revision)
    }

    static func validateShellImageRevision(
        _ model: LibraryModel, _ key: AssetKey, _ context: ContentPresentationContext?, _ revision: String?
    ) async throws -> String? {
        guard let shell = model.shell, let context else { throw CancellationError() }
        return try await shell.ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
    }
}
