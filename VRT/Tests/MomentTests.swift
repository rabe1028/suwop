import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

final class MomentTests: XCTestCase {
    private let japanese = Locale(identifier: "ja_JP")
    private let now = Date(timeIntervalSince1970: 1_767_355_200)

    func testADayNamesItsYearOnlyWhenItIsNotThisYear() {
        XCTAssertEqual(label(.days(.init(first: 20_260_101, last: 20_260_101))).title, "1月1日(木)")
        XCTAssertEqual(label(.days(.init(first: 20_251_231, last: 20_251_231))).title, "2025年12月31日(水)")
    }

    func testATripIsNamedAfterItsPeriodUntilItsPlaceIsKnown() {
        let trip = RecordGroup.days(.init(first: 20_250_131, last: 20_250_202))
        let period = label(trip)
        XCTAssertTrue(period.title.contains("1月31日") && period.title.contains("2月2日"), period.title)
        XCTAssertEqual(period.detail, "3 枚")
        let named = label(trip, place: "大阪")
        XCTAssertEqual(named.title, "大阪")
        XCTAssertEqual(named.detail, "\(period.title)・3 枚")
    }

    func testAMemoryTellsHowLongAgoItWas() {
        let memory = RecordGroup.recollection(.init(day: 2, month: 1, timeZone: "UTC", year: 2020))
        XCTAssertEqual(label(memory), MomentLabel(.init(count: 3, group: memory), now: now, locale: japanese))
        XCTAssertEqual(label(memory).title, "6 年前")
        XCTAssertEqual(label(memory).detail, "2020年1月2日・3 枚")
    }

    @MainActor func testMomentsShowTheirPhotosFromTheLatest() async throws {
        let library = try await DatedLibrary([0, 1, 3])
        let query = try library.query
        let days = try await MomentKind.days.read(query, limit: 2, now: now)
        XCTAssertEqual(days.map(\.cover?.key), [DatedLibrary.key(0), DatedLibrary.key(1)])
        XCTAssertEqual(days.map(\.count), [1, 1])
        let trips = try await MomentKind.trips.read(query, limit: 1, now: now)
        XCTAssertTrue(trips.isEmpty)
        let later = DatedLibrary.newest.addingTimeInterval(365 * 86400)
        let memories = try await MomentKind.memories.read(query, limit: 1, now: later)
        XCTAssertEqual(memories.map(\.cover?.key), [DatedLibrary.key(0)])
    }

    @MainActor func testCardsOfAHiddenSectionDoNotComeBackWithIt() async throws {
        let library = try await DatedLibrary([0, 1])
        var written: [[RecordGroupSummary]] = [[]]
        let groups = Binding(get: { written.last ?? [] }, set: { written.append($0) })
        func show(_ isShown: Bool) async {
            await library.model.showMoments(.days, limit: 12, now: now, isShown: isShown, in: groups)
        }
        await show(true)
        XCTAssertEqual(groups.wrappedValue.map(\.cover?.key), [DatedLibrary.key(0), DatedLibrary.key(1)])
        await show(false)
        XCTAssertTrue(groups.wrappedValue.isEmpty)
        written = [groups.wrappedValue]
        try await library.contain([1])
        await show(true)
        XCTAssertEqual(groups.wrappedValue.map(\.cover?.key), [DatedLibrary.key(1)])
        XCTAssertFalse(written.joined().contains { $0.cover?.key == DatedLibrary.key(0) })
    }

    private func label(_ group: RecordGroup, place: String? = nil) -> MomentLabel {
        MomentLabel(.init(count: 3, group: group), place: place, now: now, locale: japanese)
    }
}
