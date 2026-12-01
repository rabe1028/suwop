import Foundation
@testable import SuwopShell
import Testing

private func timelineRow(_ id: String) -> LibraryPresentationIndex.Row {
    .init(id: id, photo: UnifiedPhoto(assets: [], presence: .appleOnly))
}

@Test func timelineSectionsReuseTheSameKeyAndRefreshForEveryKeyChange() throws {
    let rows = [timelineRow("earlier"), timelineRow("later")]
    let dates = [
        "earlier": Date(timeIntervalSince1970: 1_709_249_400),
        "later": Date(timeIntervalSince1970: 1_709_253_000),
    ]
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = try #require(TimeZone(secondsFromGMT: 0))
    let english = Locale(identifier: "en_US")
    let japanese = Locale(identifier: "ja_JP")
    var cache = TimelineSectionCache()
    var projections = 0

    func sections(
        _ revision: UInt64, _ grouping: TimelineGrouping, _ sort: PhotoSort, _ calendar: Calendar, _ locale: Locale
    ) -> [TimelineSection] {
        cache.sections(
            revision: revision,
            grouping: grouping,
            sort: sort,
            calendar: calendar,
            locale: locale,
            rows: rows
        ) {
            projections += 1
            return dates[$0.id]
        }
    }

    let initial = sections(1, .days, .oldest, calendar, english)
    #expect(initial.count == 2)
    #expect(sections(1, .days, .oldest, calendar, english).map(\.id) == initial.map(\.id))
    #expect(projections == 2)

    _ = sections(2, .days, .oldest, calendar, english)
    #expect(projections == 4)
    #expect(sections(2, .months, .oldest, calendar, english).count == 2)
    #expect(projections == 6)
    #expect(sections(2, .months, .newest, calendar, english).map(\.photos[0].id) == ["later", "earlier"])
    #expect(projections == 8)

    calendar.timeZone = try #require(TimeZone(secondsFromGMT: -8 * 3600))
    let shifted = sections(2, .months, .newest, calendar, english)
    #expect(shifted.count == 1)
    #expect(projections == 10)
    #expect(sections(2, .months, .newest, calendar, japanese).first?.heading != shifted.first?.heading)
    #expect(projections == 12)
}

@Test func timelineSectionsKeepVisibleOrderWithinDatesAndUnknownLast() throws {
    let rows = [timelineRow("unknown"), timelineRow("older"), timelineRow("second"), timelineRow("first")]
    let old = Date(timeIntervalSince1970: 1_709_249_400)
    let new = Date(timeIntervalSince1970: 1_709_253_000)
    let dates = ["older": old, "second": new, "first": new.addingTimeInterval(3600)]
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = try #require(TimeZone(secondsFromGMT: 0))
    let locale = Locale(identifier: "en_US")
    var cache = TimelineSectionCache()

    for sort in [PhotoSort.newest, .oldest, .name] {
        let sections = cache.sections(
            revision: 1, grouping: .days, sort: sort, calendar: calendar, locale: locale, rows: rows
        ) { dates[$0.id] }
        let newestFirst = [["second", "first"], ["older"], ["unknown"]]
        let oldestFirst = [["older"], ["second", "first"], ["unknown"]]
        #expect(sections.map { $0.photos.map(\.id) } == (sort == .oldest ? oldestFirst : newestFirst))
        #expect(sections.last?.id == "unknown")
        #expect(sections.last?.heading == "撮影日不明")
    }
}

@Test func timelineSectionsKeepSystemHeadingsAndLeaveAllUngrouped() throws {
    let date = Date(timeIntervalSince1970: 1_709_253_000)
    let calendar = Calendar.current
    let day = calendar.startOfDay(for: date)
    let month = try #require(calendar.dateInterval(of: .month, for: date)?.start)
    let year = try #require(calendar.dateInterval(of: .year, for: date)?.start)
    let rows = [timelineRow("first"), timelineRow("second")]
    var cache = TimelineSectionCache()
    let expected: [(TimelineGrouping, String)] = [
        (.days, day.formatted(date: .abbreviated, time: .omitted)),
        (.months, month.formatted(.dateTime.year().month(.wide))),
        (.years, year.formatted(.dateTime.year())),
    ]
    for (grouping, heading) in expected {
        let sections = cache.sections(revision: 1, grouping: grouping, sort: .newest, rows: rows) { _ in date }
        #expect(sections.map(\.heading) == [heading])
    }
    let all = cache.sections(revision: 1, grouping: .all, sort: .newest, rows: rows) { _ in
        Issue.record("Ungrouped mode must not project the capture date")
        return nil
    }
    #expect(all.map(\.id) == ["all"])
    #expect(all.first?.heading == nil)
    #expect(all.first?.photos.map(\.id) == rows.map(\.id))
}
