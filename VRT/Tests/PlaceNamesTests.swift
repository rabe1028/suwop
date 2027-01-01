import os
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PlaceNamesTests: XCTestCase {
    func testNothingIsSentUntilTheUserStartsAndNamesAreFoundAfterwards() async throws {
        let library = try await located([0, 1])
        let gazetteer = Gazetteer()
        let places = try worker(library, gazetteer)
        let findings = try PhotoFindings(reading: silentReading(library), places: places)
        findings.follow(foreground: true, background: false)
        findings.wake()
        await places.untilIdle()
        XCTAssertEqual(gazetteer.asked, [])

        places.start()
        await places.untilIdle()
        try XCTAssertEqual(gazetteer.asked, [Self.cell(1), Self.cell(2)])
        XCTAssertEqual(places.progress?.done, 2)
        for word in ["東京都", "港区", "日本"] {
            let found = try await library.query.layout(.init(
                grouping: .all, spec: BrowserOptions(filter: .all, query: word, sort: .newest)
            ))
            XCTAssertEqual(found.total, 2, word)
        }

        XCTAssertFalse(places.isOn, "Every pass needs its own start")
        do {
            _ = try await gazetteer.lookup.name(of: Self.cell(9))
            XCTFail("The lookup must be closed once the pass has ended")
        } catch PlaceNameError.notStarted {}
        XCTAssertEqual(gazetteer.asked.count, 2)
    }

    func testPhotoProtectedSinceItWasOfferedIsNotSent() async throws {
        let library = try await located([0, 1, 2])
        let runtime = try XCTUnwrap(library.model.runtime)
        let shell = try AppleShell(root: library.root)
        shell.ordinaryContent.configure(runtime: runtime)
        var isProtected = false
        let gazetteer = Gazetteer()
        let places = try worker(library, gazetteer) { asset in
            if !isProtected {
                isProtected = true
                try await runtime.protect(DatedLibrary.key(1))
            }
            if asset.key == DatedLibrary.key(1) {
                try await shell.confirmAnalysis(of: asset, immich: nil)
            }
        }
        places.allow(true)
        places.start()
        await places.untilIdle()
        try XCTAssertEqual(gazetteer.asked, [Self.cell(1), Self.cell(3)])
        do {
            try await shell.confirmAnalysis(
                of: StoredAsset(key: DatedLibrary.key(1), name: "photo-1.jpg", revision: "1"), immich: nil
            )
            XCTFail("A protected photo must be refused before the photo library is asked")
        } catch is CancellationError {}
    }

    func testPhotoRefusedWhileWaitingForItsTurnIsNotSent() async throws {
        let library = try await located([0, 1])
        let gazetteer = Gazetteer()
        var checks = 0
        let places = try worker(library, gazetteer) { asset in
            guard asset.key == DatedLibrary.key(0) else { return }
            checks += 1
            if checks == 2 {
                throw CancellationError()
            }
        }
        places.allow(true)
        places.start()
        await places.untilIdle()
        XCTAssertEqual(checks, 2)
        try XCTAssertEqual(gazetteer.asked, [Self.cell(2)])
        XCTAssertEqual(places.progress?.pending, 1)
        XCTAssertEqual(places.progress?.failed, 0)
    }

    func testPhotosStayPendingWhenNamesCannotBeFetched() async throws {
        let failures: [any Error & Sendable] = [PlaceNameLookup.Refused(), PreviewLoadError.network(.timedOut)]
        for failure in failures {
            let library = try await located(Array(0 ..< 5))
            let gazetteer = Gazetteer(failure: failure)
            let places = try worker(library, gazetteer)
            places.allow(true)
            places.start()
            await places.untilIdle()
            XCTAssertEqual(places.progress?.pending, 5)
            XCTAssertEqual(places.progress?.failed, 0)
            XCTAssertEqual(Set(gazetteer.asked).count, InsightWorker.missesBeforeSkipping)
            XCTAssertFalse(places.isOn)
            XCTAssertEqual(places.message, "名前を取得できない写真が残っています。しばらくしてから再開してください。")
        }
    }

    func testAPassThatFailsNeedsItsOwnStartToSendAgain() async throws {
        let library = try await located([0, 1])
        let gazetteer = Gazetteer()
        var catalog: FixtureCatalog? = try FixtureCatalog(root: library.root, appleScope: "test")
        let places = try worker(library, gazetteer) { _ in
            try catalog?.execute("ALTER TABLE insight RENAME TO insight_away")
            catalog = nil
        }
        places.allow(true)
        places.start()
        await places.untilIdle()
        XCTAssertEqual(gazetteer.asked.count, 2)
        XCTAssertFalse(places.isOn)

        try FixtureCatalog(root: library.root, appleScope: "test")
            .execute("ALTER TABLE insight_away RENAME TO insight")
        places.wake()
        await places.untilIdle()
        XCTAssertEqual(gazetteer.asked.count, 2)
        await places.refresh()
        XCTAssertEqual(places.progress?.pending, 2)
    }

    func testNothingIsSentInTheBackgroundOrAfterStopping() async throws {
        let library = try await located([0, 1])
        let gazetteer = Gazetteer(holds: true)
        let places = try worker(library, gazetteer)
        let findings = try PhotoFindings(reading: silentReading(library), places: places)
        places.start()
        findings.follow(foreground: false, background: true)
        await places.untilIdle()
        XCTAssertEqual(gazetteer.asked, [])

        findings.follow(foreground: true, background: false)
        try await eventually { gazetteer.asked.count == 1 }
        findings.follow(foreground: false, background: true)
        await places.untilIdle()
        XCTAssertEqual(places.progress?.pending, 2)

        findings.follow(foreground: true, background: false)
        try await eventually { gazetteer.asked.count == 2 }
        await places.stop()
        findings.wake()
        await places.untilIdle()
        XCTAssertEqual(gazetteer.asked.count, 2)
        XCTAssertEqual(places.progress?.pending, 2)
        do {
            _ = try await gazetteer.lookup.name(of: Self.cell(9))
            XCTFail("Stopping must close the lookup")
        } catch PlaceNameError.notStarted {}
    }

    /// Every photo lies in an area of its own, a degree of latitude apart.
    private func located(_ photos: [Int]) async throws -> DatedLibrary {
        let library = try await DatedLibrary(photos)
        try FixtureCatalog(root: library.root, appleScope: "test").execute("""
        UPDATE asset SET longitude=139.7, latitude=31+CAST(substr(native_id,7) AS INTEGER)
        """)
        return library
    }

    private static func cell(_ number: Int) throws -> PlaceCell {
        try XCTUnwrap(PlaceCell(latitude: 30 + Double(number), longitude: 139.7))
    }

    private func worker(
        _ library: DatedLibrary,
        _ gazetteer: Gazetteer,
        confirm: @escaping @MainActor (StoredAsset) async throws -> Void = { _ in }
    ) throws -> InsightWorker {
        try InsightWorker(
            store: LocalStore(root: library.root),
            job: .places(lookup: gazetteer.lookup, confirm: confirm),
            surroundings: .init(needsRest: { false }, show: { await library.model.showFindings() })
        )
    }

    private func silentReading(_ library: DatedLibrary) throws -> InsightWorker {
        try InsightWorker(
            store: LocalStore(root: library.root),
            job: .reading(setting: "PlaceNamesTests-unused") { _ in throw CancellationError() }
        )
    }
}

private final class Gazetteer: Sendable {
    private let sent: OSAllocatedUnfairLock<[PlaceCell]>
    let lookup: PlaceNameLookup

    init(failure: (any Error & Sendable)? = nil, holds: Bool = false) {
        let sent = OSAllocatedUnfairLock(initialState: [PlaceCell]())
        self.sent = sent
        lookup = PlaceNameLookup(pace: PlacePace(
            interval: .milliseconds(1), firstPause: .milliseconds(1), longestPause: .milliseconds(2)
        )) { cell in
            sent.withLock { $0.append(cell) }
            if let failure {
                throw failure
            }
            if holds {
                try await Task.sleep(for: .seconds(60))
            }
            return MapPlace(countryCode: "JP", country: "日本", administrativeArea: "東京都", city: "港区")
        }
    }

    var asked: [PlaceCell] {
        sent.withLock { $0 }
    }
}
