#if canImport(CoreImage)
    import CoreImage
    import Foundation
    import ImageIO
    import UniformTypeIdentifiers

    /// Display only. Reject a whole-file response, a different range or a changed resource.
    public enum EmbeddedPreview {
        public static func validate(
            _ data: Data,
            response: HTTPURLResponse,
            offset: Int,
            length: Int,
            prior: HTTPURLResponse?
        ) throws {
            guard response.statusCode == 206, offset >= 0, length > 0, length == data.count, offset <= Int.max - length,
                  let range = response.value(forHTTPHeaderField: "Content-Range"),
                  let total = Int(range.split(separator: "/").last ?? ""),
                  range == "bytes \(offset)-\(offset + length - 1)/\(total)",
                  total >= offset + length else { throw PreviewLoadError.invalidImage }
            if let prior {
                guard prior.value(forHTTPHeaderField: "Content-Range")?.hasSuffix("/\(total)") == true,
                      prior.value(forHTTPHeaderField: "ETag") == response.value(forHTTPHeaderField: "ETag"),
                      prior.value(forHTTPHeaderField: "Last-Modified") == response
                      .value(forHTTPHeaderField: "Last-Modified") else { throw PreviewLoadError.invalidImage }
            }
        }

        public static func image(_ data: Data, width: Int, height: Int, orientation: Int, edge: Int) throws -> CGImage {
            guard (1 ... 2048).contains(edge), (1 ... 8).contains(orientation), width > 0, height > 0,
                  width <= 64_000_000 / height,
                  data.count <= 24 << 20, data.starts(with: [0xFF, 0xD8]), data.suffix(2) == Data([0xFF, 0xD9]),
                  let src = CGImageSourceCreateWithData(
                      data as CFData,
                      [kCGImageSourceShouldCache: false] as CFDictionary
                  ),
                  CGImageSourceGetType(src) as String? == UTType.jpeg.identifier,
                  let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
                  props[kCGImagePropertyPixelWidth] as? Int == width,
                  props[kCGImagePropertyPixelHeight] as? Int == height
            else { throw PreviewLoadError.invalidImage }
            let opts: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceThumbnailMaxPixelSize: edge,
                kCGImageSourceShouldCacheImmediately: true,
            ]
            guard let raster = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary), raster.width <= edge,
                  raster.height <= edge else { throw PreviewLoadError.invalidImage }
            if orientation == 1 {
                return raster
            }
            let rotated = CIImage(cgImage: raster).oriented(forExifOrientation: Int32(orientation))
            guard let result = context.createCGImage(rotated, from: rotated.extent)
            else { throw PreviewLoadError.invalidImage }
            return result
        }

        private static let context = CIContext(options: [.cacheIntermediates: false])
    }
#endif
