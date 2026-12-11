import CoreGraphics
import ImageIO
import XCTest

extension PhotoAuthorizationTests {
    @MainActor func generatedPickerTiles(
        in app: XCUIApplication, title: String
    ) throws -> [(marker: String, element: XCUIElement)] {
        let cells = app.images.matching(identifier: "PXGGridLayout-Info")
        guard cells.firstMatch.waitForExistence(timeout: 8) else {
            attachPicker(title, app)
            throw PhotoAuthorizationFailure("Missing native thumbnail images in \(title)")
        }
        attachPicker(title, app)
        let screenshot = XCUIScreen.main.screenshot()
        let source = try XCTUnwrap(CGImageSourceCreateWithData(screenshot.pngRepresentation as CFData, nil))
        let pixels = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, 0, nil))
        let bounds = app.frame
        let scale = CGAffineTransform(
            scaleX: CGFloat(pixels.width) / bounds.width,
            y: CGFloat(pixels.height) / bounds.height
        )
        return cells.allElementsBoundByIndex.compactMap { cell in
            let rect = cell.frame.offsetBy(dx: -bounds.minX, dy: -bounds.minY).applying(scale).integral
            guard let thumbnail = pixels.cropping(to: rect), let marker = fixtureMarker(thumbnail) else { return nil }
            return (marker, cell)
        }
    }

    /// Photos exposes thumbnails using OS-specific labels. Match the distinctive
    /// generated raster in the native picker, then confirm native ID and dimensions.
    private func fixtureMarker(_ image: CGImage) -> String? {
        guard let sample = CGContext(
            data: nil,
            width: 12,
            height: 12,
            bitsPerComponent: 8,
            bytesPerRow: 48,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ),
            let pixels = sample.data?.assumingMemoryBound(to: UInt8.self)
        else { return nil }
        sample.draw(image, in: CGRect(x: 0, y: 0, width: 12, height: 12))
        let grid = stride(from: 0, to: 12 * 48, by: 4)
        let light = grid.count { min(pixels[$0], pixels[$0 + 1], pixels[$0 + 2]) > 180 }
        guard light >= 30 else { return nil }
        // Relative channel contrast survives the dimming when a tile is selected.
        let red = grid.count { Int(pixels[$0]) - Int(max(pixels[$0 + 1], pixels[$0 + 2])) > 40 }
        let blue = grid.count { Int(pixels[$0 + 2]) - Int(max(pixels[$0], pixels[$0 + 1])) > 40 }
        if red >= 28, red > blue * 2 {
            return "red-landscape"
        }
        if blue >= 28, blue > red * 2 {
            return "blue-portrait"
        }
        return nil
    }
}
