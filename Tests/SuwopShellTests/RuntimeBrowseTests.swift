import SuwopShell
import Testing

@Test func atomicBrowseSnapshotsTrackTheirOwnOptionsAndNativeProgress() async throws {
    let runtime = try await browserRuntime()
    let favorites = try await runtime.browse(BrowserOptions(filter: .favorites, query: "SUMMER", sort: .newest))
    #expect(try await runtime.query.layout(.init(grouping: .all, spec: favorites.view.browser)).total == 1)
    let empty = try await runtime.browse(BrowserOptions(filter: .all, query: "missing", sort: .newest))
    #expect(empty.revision > favorites.revision)
    #expect(try await runtime.query.layout(.init(grouping: .all, spec: empty.view.browser)).total == 0)
    // A native operation changes busy/state data without resurrecting an older query.
    _ = try await runtime.update(.object(["type": .string("refresh"), "permission": .bool(false), "now": .number(1)]))
    let progress = try await runtime.snapshot()
    #expect(progress.revision > empty.revision)
    #expect(progress.view.busy)
    #expect(try await runtime.query.layout(.init(grouping: .all, spec: progress.view.browser)).total == 0)
}

@Test func cancelledBrowseDoesNotReplaceCurrentBrowserInput() async throws {
    let runtime = try await browserRuntime()
    let current = try await runtime.browse(BrowserOptions(filter: .favorites, query: "summer", sort: .newest))
    let cancelled = Task {
        withUnsafeCurrentTask { $0?.cancel() }
        await #expect(throws: CancellationError.self) {
            try await runtime.browse(BrowserOptions(filter: .all, query: "missing", sort: .newest))
        }
    }
    await cancelled.value
    let after = try await runtime.snapshot()
    #expect(after.revision == current.revision)
    #expect(try Wire.encoder().encode(after.view.browser) == Wire.encoder().encode(current.view.browser))
}

private func browserRuntime() async throws -> RustRuntime {
    let runtime = try RustRuntime(root: testCatalogRoot())
    let key = AssetKey(provider: .apple, scope: "fixture", assetID: "photo")
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: key,
        name: "SUMMER.JPG",
        revision: "1",
        resources: [PhotoResource(id: "original", name: "SUMMER.JPG", role: .image)],
        isFavorite: true
    )
    try await runtime.initializeCatalog("fixture")
    #expect(try await runtime.query.gallery().isEmpty)
    let scan = try #require(await runtime.update(.object([
        "type": .string("refresh"), "permission": .bool(false), "now": .number(0),
    ])).first)
    let snapshot = LibrarySnapshot(provider: .apple, scope: "fixture", assets: [asset], access: .full)
    #expect(try await runtime.resolve(id: scan.id, value: .from(snapshot), error: nil).isEmpty)
    return runtime
}

@Test func photosOfTheLibraryAreNotReadAsTrash() async throws {
    let runtime = try await browserRuntime()
    let key = try #require(await runtime.query.gallery().first?.preview.key)
    _ = try await runtime.ordinaryContentRevision(keys: [key], expectedRevision: nil, requiresPublishedKey: true)
    await #expect(throws: CancellationError.self) {
        try await runtime.trashContentRevision(key: key, expectedRevision: nil)
    }
}

@Test func compactOrdinaryAuthorityMatchesViewAndRejectsStaleReads() async throws {
    let runtime = try await browserRuntime()
    let view = try await runtime.view()
    let tiles = try await runtime.query.gallery()
    let key = try #require(tiles.first?.preview.key)
    let revision = try await runtime.ordinaryContentRevision(
        keys: [key], expectedRevision: nil, requiresPublishedKey: true
    )
    #expect(revision == view.privateContentRevision)
    let missing = AssetKey(provider: .apple, scope: "fixture", assetID: "missing")
    await #expect(throws: CancellationError.self) {
        try await runtime.ordinaryContentRevision(keys: [missing], expectedRevision: nil, requiresPublishedKey: true)
    }
    _ = try await runtime.update(.object(["type": .string("disconnect")]))
    await #expect(throws: CancellationError.self) {
        try await runtime.ordinaryContentRevision(keys: [key], expectedRevision: revision, requiresPublishedKey: true)
    }
    let fresh = try await runtime.view()
    #expect(fresh.privateContentRevision != revision)
}

@Test func snapshotTimingsPartitionBridgeAndDecodeWithoutChangingView() async throws {
    let runtime = try await browserRuntime()
    let snapshot = try await runtime.snapshot()
    let start = try #require(snapshot.measuredStart)
    let decode = try #require(snapshot.measuredDecodeStart)
    let end = try #require(snapshot.measuredEnd)
    #expect(start <= decode)
    #expect(decode <= end)
    #expect(snapshot.measuredDuration == end - start)
    let fresh = try await runtime.view()
    #expect(try Wire.encoder().encode(snapshot.view) == Wire.encoder().encode(fresh))
}
