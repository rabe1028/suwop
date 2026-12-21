import Foundation
import SuwopShell
#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

struct EmbeddedPreviewRead: Decodable, Sendable {
    let request: HttpRequest
    let offset, length, orientation, width, height: Int
}

extension AppleShell {
    /// Each step reuses the verified account and validates the same presentation.
    func embeddedPreview(_ key: AssetKey, connection: ImmichConnection, preview: Bool) async throws -> PlatformImage {
        let context = beginWorkflow()
        let revision = try await ordinaryContent.validate(keys: [key], context: context)
        var fields = try await thumbnailFields(
            key,
            binding: connection,
            context: context,
            revision: revision,
            preview: preview
        )
        fields["missingStatus"] = .number(404)
        func next(_ input: [String: JSONValue]) async throws -> EmbeddedPreviewRead {
            try Task.checkCancellation()
            _ = try await ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
            do {
                return try CoreBridge.utility(7, input: .object(input)).decode(EmbeddedPreviewRead.self)
            } catch { throw PreviewLoadError.http(404) }
        }
        let lookup = try await next(fields)
        let metadata = try await executeHTTP(lookup.request)
        guard metadata.status == 200 else { throw PreviewLoadError.http(Int(metadata.status)) }
        fields["metadata"] = try .from(metadata)
        let header = try await next(fields)
        let (prefix, source) = try await http.previewRange(header)
        fields["dngHeader"] = try .from(Array(prefix))
        let jpeg = try await next(fields)
        let cg = try await http.readEmbeddedJPEG(jpeg, source: source, edge: preview ? 2048 : 360)
        try Task.checkCancellation()
        _ = try await ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
        #if os(macOS)
            return PlatformImage(cgImage: cg, size: .zero)
        #else
            return PlatformImage(cgImage: cg)
        #endif
    }
}

extension HTTPExecutor {
    func readEmbeddedJPEG(_ jpeg: EmbeddedPreviewRead, source: HTTPURLResponse, edge: Int) async throws -> CGImage {
        let (bytes, _) = try await previewRange(jpeg, matching: source)
        try Task.checkCancellation()
        return try EmbeddedPreview.image(
            bytes,
            width: jpeg.width,
            height: jpeg.height,
            orientation: jpeg.orientation,
            edge: edge
        )
    }
}
