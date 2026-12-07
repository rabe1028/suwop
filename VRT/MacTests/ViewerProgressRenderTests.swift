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
        let full = try progressLines(in: image, variant: variant)
        let reference = try progressLines(in: render(variant, labelOnly: true), variant: variant)
        XCTAssertTrue(hasCompleteLabel(full, variant: variant, reference: reference))
        let last = try XCTUnwrap(full.last)

        let aboveLastLine = CGRect(x: 0, y: 0, width: image.width, height: last.lowerBound)
        let clipped = try XCTUnwrap(image.cropping(to: aboveLastLine))
        let clippedLines = try progressLines(in: clipped, variant: variant)
        XCTAssertEqual(clippedLines, Array(full.prefix(1)))
        XCTAssertFalse(hasCompleteLabel(clippedLines, variant: variant, reference: reference))
        try save(clipped, as: "control-clipped-copying-ax3")

        let insideLastLine = CGRect(x: 0, y: 0, width: image.width, height: last.upperBound - 3)
        let partlyClipped = try XCTUnwrap(image.cropping(to: insideLastLine))
        let partlyClippedLines = try progressLines(in: partlyClipped, variant: variant)
        XCTAssertEqual(partlyClippedLines.count, 2, "Part of the final line still appears in the image")
        XCTAssertFalse(hasCompleteLabel(partlyClippedLines, variant: variant, reference: reference))
        try save(partlyClipped, as: "control-partly-clipped-copying-ax3")
    }

    @MainActor private func verify(_ variant: ViewerProgressPreview) throws {
        let image = try render(variant)
        XCTAssertEqual(image.width, Int(size.width * scale))
        XCTAssertEqual(image.height, Int(size.height * scale))
        try save(image, as: "mac-\(variant.rawValue)")
        let lines = try progressLines(in: image, variant: variant)
        let reference = variant.largeText ? try progressLines(
            in: render(variant, labelOnly: true), variant: variant
        ) : nil
        XCTAssertTrue(
            hasCompleteLabel(lines, variant: variant, reference: reference),
            "Incomplete progress label: \(lines), unclipped reference: \(reference ?? [])"
        )
    }

    private func hasCompleteLabel(
        _ lines: [Range<Int>],
        variant: ViewerProgressPreview,
        reference: [Range<Int>]?
    ) -> Bool {
        let expectedLines = variant.phase == .copying ? 2 : 1
        if lines.count != expectedLines || lines.contains(where: { $0.count < Int(7 * scale) }) {
            return false
        }
        guard let reference else { return true }
        guard reference.count == lines.count else { return false }
        // The label and its reference sit on different backgrounds. Allow one
        // antialiased edge row; the three-row crop must fail on a counted line.
        return zip(lines, reference).allSatisfy { abs($0.count - $1.count) <= 1 }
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

    @MainActor private func render(_ variant: ViewerProgressPreview, labelOnly: Bool = false) throws -> CGImage {
        _ = NSApplication.shared
        let progress = LibraryProgress()
        progress.value = variant.phase.progress
        let component = PhotoOperationStatusContent(progress: progress, fallback: variant.phase.status, stop: {})
        let view = ZStack {
            Color(white: 0.9)
            if labelOnly {
                VStack(spacing: 0) {
                    component.progressText
                    Spacer(minLength: 0)
                }
                .padding(24)
            } else {
                component.padding(12)
            }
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
