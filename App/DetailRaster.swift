import CoreGraphics
import SuwopShell

/// The picture that replaces the preview once it is enlarged beyond its own pixels.
enum DetailRaster {
    /// 96 MB at four bytes per pixel, as much as all cached previews together.
    /// The usual photos of 12 and 24 megapixels keep every pixel.
    static let pixelLimit: CGFloat = 24_000_000

    static func size(of native: CGSize) -> CGSize {
        let pixels = native.width * native.height
        guard pixels > pixelLimit else { return native }
        let ratio = (pixelLimit / pixels).squareRoot()
        return CGSize(width: (native.width * ratio).rounded(.down), height: (native.height * ratio).rounded(.down))
    }

    static func isNeeded(toShow edge: CGFloat, insteadOf image: PlatformImage) -> Bool {
        edge > longEdge(of: image)
    }

    static func isSharper(_ detail: PlatformImage, than image: PlatformImage) -> Bool {
        longEdge(of: detail) > longEdge(of: image)
    }

    private static func longEdge(of image: PlatformImage) -> CGFloat {
        #if os(iOS)
            max(image.size.width, image.size.height) * image.scale
        #else
            max(image.size.width, image.size.height)
        #endif
    }
}

extension AppleShell {
    func detail(_ key: AssetKey) async throws -> PlatformImage {
        let context = beginWorkflow()
        let revision = try await ordinaryContent.validate(keys: [key], context: context)
        let image = try await embeddingAppleStore(scope: key.scope).detail(key)
        _ = try await ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
        return image
    }
}

extension LibraryModel {
    static func loadShellDetail(_ model: LibraryModel, _ key: AssetKey) async throws -> PlatformImage {
        guard let shell = model.shell else { throw SuwopError("入出力が利用できません。") }
        return try await shell.detail(key)
    }
}
