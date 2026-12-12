import SuwopShell
import Testing

func finishFixtureAppleScan(
    _ scan: EffectRequest,
    snapshot: LibrarySnapshot,
    resolve: (EffectRequest, JSONValue) throws -> [EffectRequest]
) throws {
    let fullScan: EffectRequest
    let limit = try (scan.effect["Io"]?.data ?? .null)["previewLimit"].decode(Int?.self)
    if let limit {
        let reply = try fixtureAppleScanPreview(snapshot, limit: limit)
        fullScan = try #require(resolve(scan, reply).first)
        #expect(fullScan.effect["Io"]?.type == "appleScan")
    } else {
        fullScan = scan
    }
    #expect(try resolve(fullScan, .from(snapshot)).isEmpty)
}

func fixtureAppleScanPreview(_ snapshot: LibrarySnapshot, limit: Int = 32) throws -> JSONValue {
    var preview = snapshot
    preview.assets = Array(snapshot.assets.prefix(limit))
    preview.access = .limited
    return try .object(["preview": .from(preview)])
}

extension CoreBridge {
    func initializeCatalog(_ scope: String = "library") throws {
        let event: JSONValue = .object(["type": .string("initialize"), "scope": .string(scope)])
        #expect(try call(0, input: event).decode([EffectRequest].self).isEmpty)
    }
}

extension RustRuntime {
    func initializeCatalog(_ scope: String) throws {
        #expect(try update(.object(["type": .string("initialize"), "scope": .string(scope)])).isEmpty)
    }
}
