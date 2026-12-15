import SuwopShell
import Testing

func finishFixtureAppleScan(
    _ scan: EffectRequest,
    snapshot: LibrarySnapshot,
    resolve: (EffectRequest, JSONValue) throws -> [EffectRequest]
) throws {
    var page = snapshot
    page.assets = Array(snapshot.assets.prefix(256))
    guard case var .object(fields) = try JSONValue.from(page) else { throw CancellationError() }
    var offset = page.assets.count
    if offset < snapshot.assets.count {
        fields["scan"] = .string("fixture")
    }
    var effects = try resolve(scan, .object(fields))
    while offset < snapshot.assets.count {
        let next = try #require(effects.first)
        #expect(next.effect["Io"]?.type == "appleScanNext")
        let batch = Array(snapshot.assets.dropFirst(offset).prefix(256))
        offset += batch.count
        effects = try resolve(next, .object(["assets": .from(batch), "done": .bool(offset == snapshot.assets.count)]))
    }
    if let close = effects.first {
        #expect(close.effect["Io"]?.type == "appleScanClose")
        effects = try resolve(close, .null)
    }
    #expect(effects.isEmpty)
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
