#if canImport(CryptoKit)
    import Foundation
    import SuwopShell
    import Testing

    @Test func sharedIndexRejectsWrongKeyTruncationAndTampering() throws {
        let rows = ["synced-cloud-id": String(repeating: "0", count: 64)]
        let sealed = try IndexArchive.seal(rows)
        let other = try IndexArchive.seal(rows)
        #expect(try IndexArchive.open(sealed.data, code: sealed.code) == rows)
        #expect(sealed.data.range(of: Data("synced-cloud-id".utf8)) == nil)
        #expect(throws: (any Error).self) { try IndexArchive.open(sealed.data, code: other.code) }
        #expect(throws: (any Error).self) { try IndexArchive.open(sealed.data.dropLast(), code: sealed.code) }
        var changed = sealed.data
        changed[14] ^= 1
        #expect(throws: (any Error).self) { try IndexArchive.open(changed, code: sealed.code) }
        #expect(throws: (any Error).self) { try IndexArchive.seal([:]) }
    }
#endif
