import Foundation
import SuwopShell
import Testing

#if os(iOS) && !targetEnvironment(simulator)
    @Test func catalogProtectionAllowsAccessAfterFirstUnlock() throws {
        let manager = FileManager.default
        let root = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? manager.removeItem(at: root) }
        let fresh = root.appendingPathComponent("fresh", isDirectory: true)
        let existing = root.appendingPathComponent("existing", isDirectory: true)
        let names = ["catalog.sqlite3", "catalog.sqlite3-wal", "catalog.sqlite3-shm"]
        try manager.createDirectory(at: existing, withIntermediateDirectories: true, attributes: [
            .protectionKey: FileProtectionType.none,
        ])
        for name in names {
            try Data().write(to: existing.appendingPathComponent(name), options: .noFileProtection)
        }

        _ = try LocalStore(root: fresh)
        _ = try RustRuntime(root: fresh)
        _ = try LocalStore(root: existing)

        let checked = [fresh, fresh.appendingPathComponent("catalog.sqlite3"), existing] + names.map {
            existing.appendingPathComponent($0)
        }
        for url in checked {
            let values = try url.resourceValues(forKeys: [.fileProtectionKey])
            #expect(values.fileProtection == .completeUntilFirstUserAuthentication)
        }
    }
#endif

@Test func localCatalogPersistsAcrossNativeInstancesAndSeparatesModelJobs() async throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let store = try LocalStore(root: root)
    try await RustRuntime(root: root).initializeCatalog("local-test")
    let reopened = try RustRuntime(root: root)
    try await reopened.initializeCatalog("local-test")
    #expect(try await reopened.view().appleScope == "local-test")
    let model = AnalysisModel(
        dimensions: 4, name: "fixture", preprocessing: "rgb/l2", rendition: "original", version: "1"
    )
    let budget = AnalysisBudget(cacheBytes: 8 << 20, maxBatchRows: 32, workingBytes: 128 << 20)
    let key = try await store.register(model: model, budget: budget)
    try await store.setPaused(true, modelKey: key)
    let statuses = try await store.status()
    #expect(statuses.count == 1)
    #expect(statuses.first?.state == "paused")
    #expect(try await store.pending(modelKey: key).isEmpty)
    try await store.rebuild(modelKey: key, budget: budget)
    let rebuilt = try await store.status()
    #expect(rebuilt.first?.generation != statuses.first?.generation)
}

@Test func submittedVectorsAreIndexedByTheNativeBackgroundWorker() async throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let store = try LocalStore(root: root)
    let bridge = try CoreBridge(root: root)
    try bridge.initializeCatalog("test")
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "test", assetID: "one"),
        name: "one.jpg",
        revision: "1",
        resources: [],
        isFavorite: false
    )
    let snapshot = LibrarySnapshot(provider: .apple, scope: "test", assets: [asset], access: .full)
    let scan = try #require(bridge.call(
        0,
        input: .object(["type": .string("refresh"), "permission": .bool(false), "now": .number(1)])
    ).decode([EffectRequest].self).first)
    try finishFixtureAppleScan(scan, snapshot: snapshot) { request, value in
        try bridge.call(
            1,
            input: .object(["id": .number(Double(request.id)), "response": .object(["value": value, "error": .null])])
        ).decode([EffectRequest].self)
    }
    let model = AnalysisModel(
        dimensions: 4, name: "fixture", preprocessing: "rgb/l2", rendition: "original", version: "1"
    )
    let budget = AnalysisBudget(cacheBytes: 8 << 20, maxBatchRows: 32, workingBytes: 128 << 20)
    let key = try await store.register(model: model, budget: budget)
    let pending = try await store.pending(modelKey: key)
    let job = try #require(pending.first)
    try await store.submit(modelKey: key, embeddings: [EmbeddingInput(jobId: job.id, vector: [1, 0, 0, 0])])
    var ready = false
    for _ in 0 ..< 100 {
        if try await store.status().first?.state == "ready" {
            ready = true
            break
        }
        try await Task.sleep(for: .milliseconds(100))
    }
    #expect(ready)
    let hits = try await store.search(modelKey: key, vector: [1, 0, 0, 0])
    #expect(hits.count == 1)
    #expect(hits.first?.asset.assetID == "one")
}

@Test func nativeProviderRestorationExcludesOtherModelIdentitiesAcrossABI() async throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let store = try LocalStore(root: root)
    let first = try await store.configureInference(dimensions: 256, budget: 1536 << 20)
    let second = try await store.configureInference(dimensions: 512, budget: 1536 << 20)
    var incompatible = try await store.inferenceSpec(dimensions: 256).model
    incompatible.preprocessing += "/old"
    let budget = AnalysisBudget(cacheBytes: 8 << 20, maxBatchRows: 32, workingBytes: 128 << 20)
    _ = try await store.register(model: incompatible, budget: budget)
    let all = try await store.status()
    #expect(all.count == 3)
    let compatible = try await store.compatibleInferenceStatuses()
    #expect(Set(compatible.map(\.modelKey)) == Set([first.modelKey, second.modelKey]))
    try await store.pauseInference(key: first.modelKey)
    _ = try await store.selectInference(dimensions: 256)
    let reopened = try LocalStore(root: root)
    let selected = try #require(await reopened.selectedInference())
    #expect(selected.model.dimensions == 256)
    #expect(selected.analysis?.modelKey == first.modelKey)
    #expect(selected.inference?.state == "paused")
}

@Test func onlyRebuildableDirectoriesAreExcludedFromBackupOnCreateAndReopen() async throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    // An older installation has existing derived files but no backup attributes.
    for name in ["models", "analysis"] {
        let directory = root.appendingPathComponent(name)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try Data("existing-derived-data".utf8).write(to: directory.appendingPathComponent("existing"))
    }
    _ = try LocalStore(root: root)
    try await RustRuntime(root: root).initializeCatalog("backup-test")
    _ = try LocalStore(root: root)
    let reopened = try RustRuntime(root: root)
    try await reopened.initializeCatalog("backup-test")
    #expect(try await reopened.view().appleScope == "backup-test")
    let freshRoot = root.appendingPathComponent("fresh")
    _ = try LocalStore(root: freshRoot)
    for base in [root, freshRoot] {
        for name in ["models", "analysis"] {
            var directory = base.appendingPathComponent(name)
            directory.removeAllCachedResourceValues()
            #expect(try directory.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true)
        }
        #expect(try base.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup != true)
    }
    for name in ["models", "analysis"] {
        let file = root.appendingPathComponent(name).appendingPathComponent("existing")
        #expect(try Data(contentsOf: file) == Data("existing-derived-data".utf8))
    }
    let catalog = root.appendingPathComponent("catalog.sqlite3")
    #expect(try catalog.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup != true)
}

@Test func derivedBackupSetupRejectsLinksWithoutChangingTheirTarget() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let target = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer {
        try? FileManager.default.removeItem(at: root)
        try? FileManager.default.removeItem(at: target)
    }
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
    try FileManager.default.createSymbolicLink(at: root.appendingPathComponent("models"), withDestinationURL: target)
    #expect(throws: (any Error).self) { try LocalStore(root: root) }
    #expect(try target.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup != true)
    #expect(!FileManager.default.fileExists(atPath: root.appendingPathComponent("catalog.sqlite3").path))
}
