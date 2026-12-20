#if canImport(CoreImage)
    import CoreGraphics
    import Foundation
    import ImageIO
    import SuwopShell
    import Testing
    import UniformTypeIdentifiers

    @Test func embeddedPreviewRequiresMatchingPartialResponses() throws {
        let url = try #require(URL(string: "https://example.invalid/image"))
        func response(_ range: String, etag: String = "a", status: Int = 206) throws -> HTTPURLResponse {
            try #require(HTTPURLResponse(
                url: url,
                statusCode: status,
                httpVersion: nil,
                headerFields: ["Content-Range": range, "ETag": etag]
            ))
        }
        let prefix = try response("bytes 0-3/50")
        let bytes = Data(repeating: 0, count: 4)
        try EmbeddedPreview.validate(bytes, response: prefix, offset: 0, length: 4, prior: nil)
        try EmbeddedPreview.validate(bytes, response: response("bytes 10-13/50"), offset: 10, length: 4, prior: prefix)
        for reply in try [
            response("bytes 10-13/50", status: 200),
            response("bytes 11-14/50"),
            response("bytes 10-13/51"),
            response("bytes 10-13/50", etag: "b"),
            response("bytes 10-13/13"),
        ] {
            #expect(throws: PreviewLoadError.self) {
                try EmbeddedPreview.validate(bytes, response: reply, offset: 10, length: 4, prior: prefix)
            }
        }
        #expect(throws: PreviewLoadError.self) {
            try EmbeddedPreview.validate(bytes.dropLast(), response: prefix, offset: 0, length: 4, prior: nil)
        }
    }

    @Test func embeddedJPEGIsCompleteBoundedAndOriented() throws {
        let context = try #require(CGContext(
            data: nil,
            width: 80,
            height: 40,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        ))
        let raster = try #require(context.makeImage())
        let bytes = NSMutableData()
        let dest = try #require(CGImageDestinationCreateWithData(bytes, UTType.jpeg.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(dest, raster, nil)
        try #require(CGImageDestinationFinalize(dest))
        let data = bytes as Data
        let image = try EmbeddedPreview.image(data, width: 80, height: 40, orientation: 6, edge: 40)
        #expect(image.width == 20)
        #expect(image.height == 40)
        for bad in [data.dropLast(), data.dropFirst(), Data()] {
            #expect(throws: PreviewLoadError.self) {
                try EmbeddedPreview.image(bad, width: 80, height: 40, orientation: 1, edge: 40)
            }
        }
        #expect(throws: PreviewLoadError.self) {
            try EmbeddedPreview.image(data, width: 81, height: 40, orientation: 1, edge: 40)
        }
    }
#endif
