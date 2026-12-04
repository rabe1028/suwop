import CryptoKit
import Foundation
import XCTest

final class ExternalImportHashControlTests: XCTestCase {
    @MainActor func testAnEqualLengthChangeCannotPassTheRecordedHash() async throws {
        let root = FileManager.default.temporaryDirectory.resolvingSymlinksInPath().appendingPathComponent(
            UUID().uuidString,
            isDirectory: true
        )
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let original = root.appendingPathComponent("original.png")
        try ExternalImportStagingTests.writePNG(original)

        let operation = UUID().uuidString
        let items = try await ExternalImportStaging(root: root).stage([original], operation: operation)
        let resource = try XCTUnwrap(items.first?.resources.first)
        let originalBytes = try Data(contentsOf: original)
        let expected = SHA256.hash(data: originalBytes).map { String(format: "%02x", $0) }.joined()
        XCTAssertEqual(resource.sha256, expected)
        XCTAssertEqual(resource.bytes, UInt64(originalBytes.count))
        let reopened = ExternalImportStaging(root: root)
        let staged = try await reopened.resolve(operation: operation, resource: resource)
        var changed = originalBytes
        changed[changed.startIndex] ^= 1
        try changed.write(to: staged)
        do {
            _ = try await reopened.resolve(operation: operation, resource: resource)
            XCTFail("A matching file length cannot authorize corrupted bytes")
        } catch { XCTAssertTrue(error.localizedDescription.contains("内容")) }
        XCTAssertEqual(try Data(contentsOf: original), originalBytes)
    }
}
