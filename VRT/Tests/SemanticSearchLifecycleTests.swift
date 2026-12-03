import Combine
import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class SemanticSearchLifecycleTests: XCTestCase {
    @MainActor func testContentSearchKeepsOneModelAcrossQueriesAndReleasesOnLastSceneExit() async throws {
        let fixture = try await publishedPhoto()
        let (root, store) = (fixture.root, fixture.store)
        defer { try? FileManager.default.removeItem(at: root) }
        var preparations = 0
        var embeddings = 0
        let search = SemanticSearchModel(
            store: store,
            prepareModel: { _ in preparations += 1 },
            embedQuery: { _ in
                embeddings += 1
                return InteractiveSemanticHost.sampleEmbedding
            },
            measureMemory: { InteractiveSemanticHost.ampleMemory },
            image: { _ in throw SuwopError("No image expected") }
        )
        await search.restore()
        search.presentContentSearch(sceneID: "first", presented: true)
        XCTAssertTrue(search.busy)
        try await waitForIdle(search, after: "first search warm-up")
        XCTAssertEqual(preparations, 1)
        search.presentContentSearch(sceneID: "second", presented: true)
        search.presentContentSearch(sceneID: "first", presented: false)
        for (index, query) in ["a mountain", "a snowy mountain"].enumerated() {
            search.query = query
            search.search()
            XCTAssertTrue(search.busy, "The query must start")
            try await waitForIdle(search, after: "query \(index + 1)")
            XCTAssertEqual(embeddings, index + 1)
            XCTAssertEqual(search.hits.map(\.asset.assetID), ["one"])
        }
        XCTAssertEqual(preparations, 1)
        search.presentContentSearch(sceneID: "second", presented: false)
        search.presentContentSearch(sceneID: "first", presented: true)
        XCTAssertTrue(search.busy)
        try await waitForIdle(search, after: "new warm-up after closing the last scene")
        XCTAssertEqual(preparations, 2)
        search.presentContentSearch(sceneID: "first", presented: false)
        let state = try await store.inferenceStatus(key: fixture.key)
        XCTAssertEqual(state?.state, "paused", "An opportunistic warm-up never resumes analysis")
    }

    @MainActor private func waitForIdle(_ search: SemanticSearchModel, after operation: String) async throws {
        let idle = XCTestExpectation(description: "Semantic search finished \(operation)")
        let observation = search.$busy.first { !$0 }.sink { _ in idle.fulfill() }
        defer { observation.cancel() }
        guard await XCTWaiter.fulfillment(of: [idle], timeout: 10) == .completed else {
            throw SuwopError("Semantic search did not finish \(operation): \(search.message)")
        }
        XCTAssertFalse(search.busy, operation)
    }

    @MainActor func testLeavingSearchCancelsPreparationAndAllowsFreshPreparationOnReturn() async throws {
        let fixture = try await publishedPhoto()
        let (root, store) = (fixture.root, fixture.store)
        defer { try? FileManager.default.removeItem(at: root) }
        var preparations = 0
        var cancelled = false
        var finishFirst: CheckedContinuation<Void, Never>?
        let search = SemanticSearchModel(
            store: store,
            prepareModel: { _ in
                preparations += 1
                if preparations == 1 {
                    // A native compilation can finish after cancellation. Simulate that late return.
                    await withCheckedContinuation { finishFirst = $0 }
                    cancelled = Task.isCancelled
                }
            },
            measureMemory: { InteractiveSemanticHost.ampleMemory },
            image: { _ in throw SuwopError("No image expected") }
        )
        defer { finishFirst?.resume() }
        await search.restore()
        search.presentContentSearch(sceneID: "test", presented: true)
        try await settle { finishFirst != nil && search.preparingSearch }
        search.presentContentSearch(sceneID: "test", presented: false)
        search.presentContentSearch(sceneID: "test", presented: true)
        XCTAssertTrue(search.preparingSearch)
        XCTAssertEqual(preparations, 1)
        finishFirst?.resume()
        finishFirst = nil
        try await settle { preparations == 2 && !search.busy }
        XCTAssertTrue(cancelled)
        XCTAssertFalse(search.preparingSearch)
        search.presentContentSearch(sceneID: "test", presented: false)
        let state = try await store.inferenceStatus(key: fixture.key)
        XCTAssertEqual(state?.state, "paused")
        XCTAssertNil(state?.error)
    }

    @MainActor func testTextReadyStillRequiresColdAdmissionBeforeVisionCanPublish() async throws {
        let fixture = try await publishedPhoto()
        let (root, store) = (fixture.root, fixture.store)
        defer { try? FileManager.default.removeItem(at: root) }
        let warmOnly = InferenceMemory(resident: 64 << 20, available: 128 << 20, pressure: false)
        let sample = MemoryFixture(warmOnly)
        var preparations: [SemanticSearchModel.ModelReadiness] = []
        var imageReads = 0
        var imageEmbeddings = 0
        let spec = try await store.inferenceSpec(dimensions: 256)
        let patches = try await store.embeddingCanary(spec).patches
        let search = SemanticSearchModel(
            store: store,
            prepareModel: { preparations.append($0) },
            embedQuery: { _ in InteractiveSemanticHost.sampleEmbedding },
            embedImage: { _, _ in
                imageEmbeddings += 1
                return InteractiveSemanticHost.sampleEmbedding
            },
            measureMemory: { sample.value },
            image: { _ in
                imageReads += 1
                return patches
            }
        )
        await search.restore()
        search.presentContentSearch(sceneID: "test", presented: true)
        try await settle { !search.busy }
        XCTAssertEqual(preparations, [], "Cold preview denied by real Rust admission")
        let preview = try await store.inferenceStatus(key: fixture.key)
        XCTAssertEqual(preview?.state, "paused")
        XCTAssertNil(preview?.error, "A denied preview must not persist a new pause reason")

        sample.value = InteractiveSemanticHost.ampleMemory
        search.query = "a mountain"
        search.search()
        try await settle { !search.busy }
        XCTAssertEqual(preparations, [.text])
        XCTAssertEqual(search.hits.map(\.asset.assetID), ["one"])
        XCTAssertEqual(imageReads, 0)

        try await addPendingPhoto(to: store)
        let existing = try await store.status().first
        let pending = try await store.pending(modelKey: fixture.key)
        XCTAssertEqual(pending.map(\.asset.key.assetID), ["two"])

        sample.value = warmOnly
        search.start()
        try await settle { !search.busy }
        let denied = try await store.inferenceStatus(key: fixture.key)
        XCTAssertEqual(denied?.state, "paused")
        XCTAssertNotNil(denied?.error)
        XCTAssertEqual(preparations, [.text], "Vision must be rejected before any native loading")
        XCTAssertEqual(imageReads, 0)
        XCTAssertEqual(imageEmbeddings, 0)
        let afterDenial = try await store.status().first
        XCTAssertEqual(afterDenial?.activeGeneration, existing?.activeGeneration)
        XCTAssertEqual(afterDenial?.indexed, 1)
        let remaining = try await store.pending(modelKey: fixture.key)
        XCTAssertEqual(remaining.map(\.id), pending.map(\.id))

        sample.value = InteractiveSemanticHost.ampleMemory
        search.start()
        try await settle { !search.busy }
        XCTAssertEqual(preparations, [.text, .vision])
        XCTAssertEqual(imageReads, 1)
        XCTAssertEqual(imageEmbeddings, 1)
        XCTAssertEqual(search.status?.indexed, 2)
        search.search()
        try await settle { !search.busy }
        XCTAssertEqual(Set(search.hits.map(\.asset.assetID)), Set(["one", "two"]))
        XCTAssertEqual(preparations, [.text, .vision], "Vision readiness reuses the checked text runtime")
        search.presentContentSearch(sceneID: "test", presented: false)
    }

    @MainActor private func addPendingPhoto(to store: LocalStore) async throws {
        guard case var .object(state) = try await store.read(),
              case let .array(snapshots) = state["snapshots"],
              case var .object(snapshot) = snapshots.first,
              case var .array(assets) = snapshot["assets"],
              case var .object(asset) = assets.first,
              case var .object(key) = asset["key"]
        else { throw SuwopError("Missing fixture photo") }
        key["assetID"] = .string("two")
        asset["key"] = .object(key)
        asset["name"] = .string("two.jpg")
        assets.append(.object(asset))
        snapshot["assets"] = .array(assets)
        state["snapshots"] = .array([.object(snapshot)])
        try await store.persist(.object(state))
    }

    @MainActor private final class MemoryFixture {
        var value: InferenceMemory

        init(_ value: InferenceMemory) {
            self.value = value
        }
    }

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
        try await InteractiveSemanticHost.publishSampleVector(store: store, key: configured.modelKey)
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
