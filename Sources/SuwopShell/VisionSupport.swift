#if canImport(Vision)
    import CoreGraphics
    import Foundation

    enum VisionFailure {
        static func hidingDetails<Value: Sendable>(_ work: () async throws -> Value) async throws -> Value {
            do {
                let value = try await work()
                try Task.checkCancellation()
                return value
            } catch {
                throw Task.isCancelled ? CancellationError() : SuwopError("写真の内容を読み取れません。")
            }
        }
    }

    enum ImageContent {
        private static let smallestSide = 3

        static func isEmpty(_ image: CGImage) throws -> Bool {
            guard min(image.width, image.height) >= smallestSide else { return true }
            return try isSingleColor(image)
        }

        private static func isSingleColor(_ image: CGImage) throws -> Bool {
            guard let context = CGContext(
                data: nil,
                width: image.width,
                height: image.height,
                bitsPerComponent: 8,
                bytesPerRow: image.width * 4,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { throw SuwopError("解析用画像を変換できません。") }
            context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            guard let bytes = context.data else { throw SuwopError("解析用画像を変換できません。") }
            let length = image.width * image.height * 4
            return memcmp(bytes, bytes + 4, length - 4) == 0
        }
    }
#endif
