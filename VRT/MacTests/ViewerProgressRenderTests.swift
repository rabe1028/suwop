import AppKit
import ImageIO
import SwiftUI
import UniformTypeIdentifiers
import XCTest

final class ViewerProgressRenderTests: XCTestCase {
    private let size = CGSize(width: 402, height: 270)
    private let scale: CGFloat = 3

    @MainActor func testPreparingStandard() throws {
        try verify(.preparing)
    }

    @MainActor func testPreparingAX3() throws {
        try verify(.preparingLargeText)
    }

    @MainActor func testCopyingStandard() throws {
        try verify(.copying)
    }

    @MainActor func testCopyingAX3() throws {
        try verify(.copyingLargeText)
    }

    @MainActor func testClippedAX3ImageLosesTheLastLine() throws {
        let variant = ViewerProgressPreview.copyingLargeText
        let image = try render(variant)
        let clip = CGRect(x: 0, y: 0, width: image.width, height: Int(40 * scale))
        let clipped = try XCTUnwrap(image.cropping(to: clip))
        let full = try progressLines(in: image, variant: variant)
        let partial = try progressLines(in: clipped, variant: variant)
        XCTAssertEqual(full.count, 2)
        XCTAssertEqual(partial, Array(full.prefix(1)), "Only the first line should survive the clipped viewport")
        try save(clipped, as: "control-clipped-copying-ax3")
    }

    @MainActor private func verify(_ variant: ViewerProgressPreview) throws {
        let image = try render(variant)
        XCTAssertEqual(image.width, Int(size.width * scale))
        XCTAssertEqual(image.height, Int(size.height * scale))
        try save(image, as: "mac-\(variant.rawValue)")
        let lines = try progressLines(in: image, variant: variant)
        XCTAssertEqual(lines.count, variant.phase == .copying ? 2 : 1, "Incomplete progress label: \(lines)")
    }

    private func save(_ image: CGImage, as name: String) throws {
        guard let path = ProcessInfo.processInfo.environment["SUWOP_MAC_PROBE_OUTPUT"] else { return }
        let png = NSMutableData()
        let destination = try XCTUnwrap(CGImageDestinationCreateWithData(
            png,
            UTType.png.identifier as CFString,
            1,
            nil
        ))
        CGImageDestinationAddImage(destination, image, nil)
        XCTAssertTrue(CGImageDestinationFinalize(destination))
        let output = URL(fileURLWithPath: path, isDirectory: true).appendingPathComponent("\(name).png")
        try (png as Data).write(to: output, options: .atomic)
    }

    private func progressLines(in image: CGImage, variant: ViewerProgressPreview) throws -> [Range<Int>] {
        let width = image.width
        let height = image.height
        let context = try XCTUnwrap(CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width,
            space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: CGImageAlphaInfo.none.rawValue
        ))
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        let pixels = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)

        // Exclude the actions to the left/right of the regular label and
        // below the AX3 label. Scan only the progress area of either layout.
        let labelColumns = variant.largeText ? 24 ..< 378 : 56 ..< 317
        let columns = Int(CGFloat(labelColumns.lowerBound) * scale) ..< Int(CGFloat(labelColumns.upperBound) * scale)
        let bottom = variant.largeText ? min(height, Int(size.height * scale / 2)) : height
        var lines: [Range<Int>] = []
        var lineStart: Int?
        for row in 0 ..< bottom {
            let ink = columns.count { pixels[row * context.bytesPerRow + $0] < 144 }
            if ink >= 14 {
                if lineStart == nil {
                    lineStart = row
                }
            } else if let start = lineStart {
                lines.append(start ..< row)
                lineStart = nil
            }
        }
        if let lineStart {
            lines.append(lineStart ..< bottom)
        }
        return lines
    }

    @MainActor private func render(_ variant: ViewerProgressPreview) throws -> CGImage {
        let progress = LibraryProgress()
        progress.value = variant.phase.progress
        let view = ZStack {
            Color(white: 0.9)
            PhotoOperationStatusContent(progress: progress, fallback: variant.phase.status, stop: {})
                .padding(12)
        }
        .frame(width: size.width, height: size.height)
        .environment(\.colorScheme, .light)
        .environment(\.locale, Locale(identifier: "ja_JP"))
        .environment(\.calendar, Calendar(identifier: .gregorian))
        .environment(\.timeZone, .gmt)
        .environment(\.dynamicTypeSize, variant.largeText ? .accessibility3 : .large)
        .progressViewStyle(StillProgressStyle())
        let host = NSHostingView(rootView: view)
        let bounds = CGRect(origin: .zero, size: size)
        host.frame = bounds
        let window = NSWindow(contentRect: bounds, styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        defer { window.contentView = nil }
        host.layoutSubtreeIfNeeded()
        let bitmap = try XCTUnwrap(NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(size.width * scale),
            pixelsHigh: Int(size.height * scale),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ))
        bitmap.size = size
        host.cacheDisplay(in: bounds, to: bitmap)
        return try XCTUnwrap(bitmap.cgImage)
    }
}
