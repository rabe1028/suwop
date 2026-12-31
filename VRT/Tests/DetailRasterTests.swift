import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class DetailRasterTests: XCTestCase {
    func testUsualPhotosKeepEveryPixel() {
        for size in [CGSize(width: 4032, height: 3024), CGSize(width: 4284, height: 5712 * 0.98)] {
            XCTAssertEqual(DetailRaster.size(of: size), size)
        }
    }

    func testLargePhotosStayWithinTheLimit() {
        for native in [CGSize(width: 8064, height: 6048), CGSize(width: 16000, height: 3000)] {
            let size = DetailRaster.size(of: native)
            XCTAssertLessThanOrEqual(size.width * size.height, DetailRaster.pixelLimit)
            XCTAssertGreaterThan(size.width * size.height, DetailRaster.pixelLimit * 0.99)
            XCTAssertEqual(size.width / size.height, native.width / native.height, accuracy: 0.01)
        }
    }

    func testDetailIsAskedForOnlyBeyondThePixelsOfThePreview() throws {
        let preview = try image(width: 200, height: 100)
        XCTAssertFalse(DetailRaster.isNeeded(toShow: 200, insteadOf: preview))
        XCTAssertTrue(DetailRaster.isNeeded(toShow: 201, insteadOf: preview))
        try XCTAssertTrue(DetailRaster.isSharper(image(width: 400, height: 200), than: preview))
        try XCTAssertFalse(DetailRaster.isSharper(image(width: 200, height: 100), than: preview))
    }

    func testDetailIsNotUsedAfterTheAccessChanged() async throws {
        let library = try await DatedLibrary([0])
        let model = library.model
        model.fetchDetail = { _, _ in PlatformImage() }
        _ = try await model.detail(DatedLibrary.key(0))
        model.fetchDetail = { model, _ in
            model.invalidateThumbnails()
            return PlatformImage()
        }
        await assertRefused { try await model.detail(DatedLibrary.key(0)) }
    }

    func testDetailOfARemovedPhotoIsRefusedBeforeItIsRead() async throws {
        let library = try await DatedLibrary([0, 1])
        try await library.contain([1])
        var reads = 0
        library.model.fetchDetail = { _, _ in
            reads += 1
            return PlatformImage()
        }
        await assertRefused { try await library.model.detail(DatedLibrary.key(0)) }
        XCTAssertEqual(reads, 0)
    }

    func testReadOnlyPhotoHasNoDetail() async throws {
        let library = try await DatedLibrary([0])
        var reads = 0
        library.model.fetchDetail = { _, _ in
            reads += 1
            return PlatformImage()
        }
        try library.makeReadOnly(0)
        await assertRefused { try await library.model.detail(DatedLibrary.key(0)) }
        XCTAssertEqual(reads, 0)
    }

    func testOnlyApplePhotosHasDetail() async throws {
        let library = try await DatedLibrary([0])
        var reads = 0
        library.model.fetchDetail = { _, _ in
            reads += 1
            return PlatformImage()
        }
        let remote = AssetKey(provider: .immich, scope: "test", assetID: "photo-0")
        await assertRefused { try await library.model.detail(remote) }
        XCTAssertEqual(reads, 0)
    }

    private func assertRefused(_ read: () async throws -> PlatformImage, line: UInt = #line) async {
        do {
            _ = try await read()
            XCTFail("The picture must not be used", line: line)
        } catch {}
    }

    private func image(width: Int, height: Int) throws -> PlatformImage {
        let context = try XCTUnwrap(CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        let bitmap = try XCTUnwrap(context.makeImage())
        #if os(iOS)
            return UIImage(cgImage: bitmap)
        #else
            return NSImage(cgImage: bitmap, size: .zero)
        #endif
    }
}
