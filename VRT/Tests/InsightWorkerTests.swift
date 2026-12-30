import CoreGraphics
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class InsightWorkerTests: XCTestCase {
    private let setting = "InsightWorkerTests-" + UUID().uuidString

    override func tearDown() async throws {
        UserDefaults.standard.removeObject(forKey: setting)
    }

    func testFindingsAreKeptAndReachTheScreens() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let reader = Reader()
        let worker = try worker(library, reader)
        let before = library.model.catalogSeq
        worker.allow(true)
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(reader.pictures.sorted(), ["photo-0", "photo-1", "photo-2"], "One picture serves both kinds")
        XCTAssertEqual(worker.progress?.done, 3)
        XCTAssertEqual(worker.progress?.pending, 0)
        let found = try await library.query.layout(.init(grouping: .all, spec: BrowserOptions(
            conditions: PhotoConditions(labels: [.receipts]), filter: .all, query: "", sort: .newest
        )))
        XCTAssertEqual(found.total, 3)
        let said = try await library.query.searchOutline(.init(spec: BrowserOptions(
            filter: .all, query: "りんご", sort: .newest
        )))
        XCTAssertEqual(said.fields?.map(\.field), [.recognizedText])
        XCTAssertEqual(said.fields?.map(\.count), [3])
        XCTAssertGreaterThan(library.model.catalogSeq, before, "The screens read the lists again")
        XCTAssertEqual(worker.message, "読み取った文字と場面から検索できます。")
    }

    func testNothingIsReadUntilTheUserStartsAndASceneIsThere() async throws {
        let library = try await DatedLibrary([0])
        let reader = Reader()
        let worker = try worker(library, reader)
        worker.allow(true)
        worker.wake()
        await worker.untilIdle()
        XCTAssertEqual(reader.pictures, [])
        worker.allow(false)
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(reader.pictures, [])
        worker.allow(true)
        await worker.untilIdle()
        XCTAssertEqual(reader.pictures, ["photo-0"])
    }

    func testPhotoThatMayNoLongerBeShownIsNotRead() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let shell = try AppleShell(root: library.root)
        let runtime = try XCTUnwrap(library.model.runtime)
        shell.ordinaryContent.configure(runtime: runtime)
        let reader = Reader()
        let shown = try await shell.ordinaryContent.validate(
            keys: [DatedLibrary.key(1)], context: shell.beginWorkflow()
        )
        XCTAssertNotNil(shown)
        let worker = try worker(library, reader) { asset in
            if asset.key == DatedLibrary.key(1) {
                return try await shell.analysisPicture(asset, immich: nil)
            }
            if asset.key == DatedLibrary.key(0) {
                try await runtime.protect(DatedLibrary.key(1))
            }
            return try reader.picture(asset)
        }
        worker.allow(true)
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(reader.texts, 2)
        XCTAssertEqual(worker.progress?.done, 2)
        XCTAssertEqual(worker.progress?.pending, 0, "A protected photo is no longer counted")
        XCTAssertEqual(worker.progress?.failed, 0)
        do {
            _ = try await shell.analysisPicture(
                StoredAsset(key: DatedLibrary.key(1), name: "photo-1.jpg", revision: "1"), immich: nil
            )
            XCTFail("A protected photo must be refused before the photo library is asked")
        } catch is CancellationError {}
    }

    func testStoppingKeepsFindingsAndResumingReadsOnlyTheRest() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let reader = Reader()
        reader.pausesAfter = 2
        let worker = try worker(library, reader)
        worker.allow(true)
        worker.start()
        try await eventually { reader.isPaused }
        await worker.stop()
        XCTAssertEqual(worker.progress?.done, 2)
        XCTAssertEqual(worker.message, "停止しました。読み取った結果は保持しています。")
        worker.wake()
        await worker.untilIdle()
        XCTAssertEqual(reader.texts, 2)
        reader.pausesAfter = nil
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(reader.texts, 3)
        XCTAssertEqual(worker.progress?.done, 3)
    }

    func testWaitsForTheEmbeddingsAndForTheDeviceToRest() async throws {
        let library = try await DatedLibrary([0])
        let reader = Reader()
        let device = Device()
        let worker = try worker(library, reader, surroundings: .init(
            waitsForOthers: { device.isBusy }, needsRest: { device.isHot }
        ))
        worker.allow(true)
        worker.start()
        try await eventually { worker.message?.contains("温度") == true }
        device.isHot = false
        try await eventually { worker.message?.contains("ほかの解析") == true }
        XCTAssertEqual(reader.pictures, [])
        device.isBusy = false
        await worker.untilIdle()
        XCTAssertEqual(reader.pictures, ["photo-0"])
    }

    func testScreensAreRefreshedForManyPhotosAtOnce() async throws {
        let library = try await DatedLibrary(Array(0 ..< 70))
        let reader = Reader()
        var refreshes = 0
        let worker = try worker(library, reader, surroundings: .init(
            needsRest: { false }, show: { refreshes += 1 }
        ))
        worker.allow(true)
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(worker.progress?.done, 70)
        XCTAssertEqual(refreshes, 1)
        worker.wake()
        await worker.untilIdle()
        XCTAssertEqual(refreshes, 1, "Nothing new was found")
    }

    func testUnreachableSourceLeavesPhotosForLater() async throws {
        let library = try await DatedLibrary(Array(0 ..< 8))
        let reader = Reader()
        reader.failure = PreviewLoadError.network(.timedOut)
        let worker = try worker(library, reader)
        worker.allow(true)
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(reader.pictures.count, InsightWorker.missesBeforeSkipping)
        XCTAssertEqual(worker.progress?.pending, 8)
        XCTAssertEqual(worker.progress?.failed, 0)
        XCTAssertTrue(worker.isOn)
        reader.failure = nil
        worker.wake()
        await worker.untilIdle()
        XCTAssertEqual(worker.progress?.done, 8)
    }

    func testPictureThatCannotBeReadIsTriedAgainOnlyOnRequest() async throws {
        let library = try await DatedLibrary([0])
        let reader = Reader()
        reader.failure = PreviewLoadError.invalidImage
        let worker = try worker(library, reader)
        worker.allow(true)
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(worker.progress?.failed, 1)
        reader.failure = nil
        worker.wake()
        await worker.untilIdle()
        XCTAssertEqual(reader.pictures.count, 1)
        await worker.retryFailed()
        await worker.untilIdle()
        XCTAssertEqual(worker.progress?.failed, 0)
        XCTAssertEqual(worker.progress?.done, 1)
    }

    func testPhotosWithoutAUsablePictureDoNotHoldUpTheRest() async throws {
        let library = try await DatedLibrary(Array(0 ..< 8))
        let reader = Reader()
        let worker = try worker(library, reader) { asset in
            switch asset.key.assetID {
            case "photo-0", "photo-2", "photo-4": throw PreviewLoadError.invalidImage
            case "photo-1", "photo-3", "photo-5": throw PreviewLoadError.http(404)
            default: return try reader.picture(asset)
            }
        }
        worker.allow(true)
        worker.start()
        await worker.untilIdle()
        XCTAssertEqual(worker.progress?.failed, 6)
        XCTAssertEqual(worker.progress?.done, 2)
        XCTAssertEqual(worker.progress?.pending, 0)
        XCTAssertEqual(worker.message, "読み取った文字と場面から検索できます。")
    }

    func testReadingFollowsTheScenesAndTheBackgroundTask() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let reader = Reader()
        reader.pausesAfter = 1
        let search = try SyntheticContent.search(in: LocalStore(root: library.root))
        let worker = try worker(library, reader)
        search.findings = try PhotoFindings(reading: worker, places: InsightWorker(
            store: LocalStore(root: library.root), job: .places { _ in XCTFail("Places were not asked for") }
        ))
        var requests = 0
        search.requestBackgroundTime = { requests += 1 }
        worker.start()
        search.scene(id: "test", active: true)
        try await eventually { reader.isPaused }
        search.scene(id: "test", active: false)
        XCTAssertEqual(requests, 1)
        await worker.untilIdle()
        XCTAssertEqual(reader.texts, 1)

        reader.pausesAfter = 2
        let expired = Task { await search.analyzeInBackground() }
        try await eventually { reader.isPaused }
        expired.cancel()
        let finished = await expired.value
        XCTAssertFalse(finished)
        XCTAssertEqual(requests, 2, "Remaining photos need another background task")
        XCTAssertEqual(worker.progress?.done, 2)

        reader.pausesAfter = nil
        let completed = await search.analyzeInBackground()
        XCTAssertTrue(completed)
        XCTAssertEqual(worker.progress?.done, 3)
        worker.wake()
        XCTAssertFalse(worker.isRunning, "Nothing runs once the background task has ended")
    }

    private func worker(
        _ library: DatedLibrary,
        _ reader: Reader,
        surroundings: InsightWorker.Surroundings? = nil,
        picture: (@MainActor (StoredAsset) async throws -> CGImage)? = nil
    ) throws -> InsightWorker {
        try InsightWorker(
            store: LocalStore(root: library.root),
            job: .reading(
                text: { _ in await reader.text() },
                scene: { _ in .scene(.init(labels: [.receipts], words: ["レシート"])) },
                setting: setting,
                picture: picture ?? { try reader.picture($0) }
            ),
            surroundings: surroundings ?? .init(
                needsRest: { false }, show: { await library.model.showFindings() }
            ),
            pace: .init(wait: .milliseconds(5), rest: .milliseconds(5))
        )
    }
}

@MainActor private final class Device {
    var isHot = true
    var isBusy = true
}

@MainActor private final class Reader {
    var pictures: [String] = []
    var texts = 0
    var failure: (any Error)?
    var pausesAfter: Int?
    private(set) var isPaused = false

    func picture(_ asset: StoredAsset) throws -> CGImage {
        pictures.append(asset.key.assetID)
        if let failure {
            throw failure
        }
        guard let image = CGContext(
            data: nil,
            width: 1,
            height: 1,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )?.makeImage() else { throw CancellationError() }
        return image
    }

    func text() async -> InsightOutcome {
        if texts == pausesAfter {
            isPaused = true
            try? await Task.sleep(for: .seconds(60))
            isPaused = false
        } else {
            texts += 1
        }
        return .text(.init(text: "りんご 380円"))
    }
}

extension RustRuntime {
    /// Protects a photo through the same commands as the app.
    func protect(_ key: AssetKey) async throws {
        let scene = JSONValue.string("11111111-1111-4111-8111-111111111111")
        let grant = JSONValue.string("22222222-2222-4222-8222-222222222222")
        let events: [[String: JSONValue]] = try [
            [
                "type": .string("sceneChanged"), "subsystem": .string("protected"),
                "sceneID": scene, "phase": .string("active"),
            ],
            [
                "type": .string("beginProtectedAccess"), "challengeID": grant, "sceneID": scene,
                "purpose": .string(ProtectedPurpose.protect.rawValue),
            ],
            [
                "type": .string("protectPhotos"), "keys": .from([key]), "grantID": grant,
                "operationID": .string("33333333-3333-4333-8333-333333333333"),
            ],
        ]
        for event in events {
            var requests = try update(.object(event))
            while !requests.isEmpty {
                let request = requests.removeFirst()
                var value = JSONValue.null
                if let operation = request.effect["Io"], operation.type == "authenticateProtected" {
                    let asked = try (operation.data?["challenge"] ?? .null).decode(ProtectedChallenge.self)
                    value = try .from(ProtectedAuthResult(
                        challengeID: asked.challengeID, outcome: .success, sceneID: asked.sceneID, scope: asked.scope
                    ))
                }
                requests += try resolve(request, value: value, error: nil)
            }
        }
    }
}
