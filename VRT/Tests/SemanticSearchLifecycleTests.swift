import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class SemanticSearchLifecycleTests: XCTestCase {
    @MainActor func testContentSearchKeepsOneModelAcrossQueriesAndReleasesOnLastSceneExit() async throws {
        let fixture = try await publishedPhoto()
        let (root, store) = (fixture.root, fixture.store)
        defer { try? FileManager.default.removeItem(at: root) }
        var preparations = 0
        let search = SemanticSearchModel(
            store: store,
            prepareModel: { preparations += 1 },
            embedQuery: { _ in Self.testEmbedding },
            image: { _ in throw SuwopError("No image expected") }
        )
        await search.restore()
        search.presentContentSearch(sceneID: "first", presented: true)
        try await settle { preparations == 1 && !search.busy }
        search.presentContentSearch(sceneID: "second", presented: true)
        search.presentContentSearch(sceneID: "first", presented: false)
        for query in ["a mountain", "a snowy mountain"] {
            search.query = query
            search.search()
            try await settle { !search.busy }
            XCTAssertEqual(search.hits.map(\.asset.assetID), ["one"])
        }
        XCTAssertEqual(preparations, 1)
        search.presentContentSearch(sceneID: "second", presented: false)
        search.presentContentSearch(sceneID: "first", presented: true)
        try await settle { preparations == 2 && !search.busy }
        search.presentContentSearch(sceneID: "first", presented: false)
        let state = try await store.inferenceStatus(key: fixture.key)
        XCTAssertEqual(state?.state, "paused", "An opportunistic warm-up never resumes analysis")
    }

    @MainActor func testLeavingSearchCancelsPreparationAndAllowsFreshPreparationOnReturn() async throws {
        let fixture = try await publishedPhoto()
        let (root, store) = (fixture.root, fixture.store)
        defer { try? FileManager.default.removeItem(at: root) }
        var preparations = 0
        var cancelled = false
        let search = SemanticSearchModel(
            store: store,
            prepareModel: {
                preparations += 1
                if preparations == 1 {
                    do {
                        try await Task.sleep(for: .seconds(60))
                    } catch {
                        cancelled = true
                        throw error
                    }
                }
            },
            image: { _ in throw SuwopError("No image expected") }
        )
        await search.restore()
        search.presentContentSearch(sceneID: "test", presented: true)
        try await settle { preparations == 1 && search.preparingSearch }
        search.presentContentSearch(sceneID: "test", presented: false)
        search.presentContentSearch(sceneID: "test", presented: true)
        try await settle { preparations == 2 && !search.busy }
        XCTAssertTrue(cancelled)
        XCTAssertFalse(search.preparingSearch)
        search.presentContentSearch(sceneID: "test", presented: false)
        let state = try await store.inferenceStatus(key: fixture.key)
        XCTAssertEqual(state?.state, "paused")
        XCTAssertNil(state?.error)
    }

    private static let testEmbedding: [Float] = [1] + Array(repeating: 0, count: 767)

    private struct PublishedPhoto {
        let root: URL
        let store: LocalStore
        let key: String
    }

    @MainActor private func publishedPhoto() async throws -> PublishedPhoto {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let store = try LocalStore(root: root)
        try await store.persist(Wire.decoder().decode(
            JSONValue.self,
            from: Data(InteractiveSemanticHost.failedPhoto.utf8)
        ))
        let configured = try await store.configureInference(dimensions: 256, budget: 1536 << 20)
        let jobs = try await store.pending(modelKey: configured.modelKey)
        let job = try XCTUnwrap(jobs.first)
        let vector = try await store.projectEmbedding(Self.testEmbedding, dimensions: 256)
        try await store.submit(
            modelKey: configured.modelKey,
            embeddings: [.init(jobId: job.id, vector: vector.map(Double.init))]
        )
        try await SemanticSearchModel.waitForPublication(snapshot: {
            try? await store.status().first
        }, suspended: { false })
        let ready = try await store.status().first
        XCTAssertNotNil(ready?.activeGeneration)
        try await store.pauseInference(key: configured.modelKey)
        return PublishedPhoto(root: root, store: store, key: configured.modelKey)
    }

    @MainActor private func settle(_ condition: () -> Bool) async throws {
        for _ in 0 ..< 200 {
            if condition() {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("Semantic search scheduling did not settle")
    }
}
