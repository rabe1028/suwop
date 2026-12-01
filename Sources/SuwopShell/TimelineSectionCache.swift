import Foundation

public enum TimelineGrouping: String, CaseIterable, Identifiable {
    case all, days, months, years
    public var id: String {
        rawValue
    }

    public var title: String {
        switch self {
        case .all: "すべて"
        case .days: "日"
        case .months: "月"
        case .years: "年"
        }
    }

    fileprivate func date(_ capturedAt: Date?, calendar: Calendar) -> Date? {
        guard let date = capturedAt else { return nil }
        switch self {
        case .all: return date
        case .days: return calendar.startOfDay(for: date)
        case .months: return calendar.dateInterval(of: .month, for: date)?.start
        case .years: return calendar.dateInterval(of: .year, for: date)?.start
        }
    }

    fileprivate func heading(_ date: Date?, calendar: Calendar, locale: Locale) -> String {
        guard let date else { return "撮影日不明" }
        let style = Date.FormatStyle(locale: locale, calendar: calendar, timeZone: calendar.timeZone)
        switch self {
        case .all, .days:
            return date.formatted(
                Date.FormatStyle(
                    date: .abbreviated, time: .omitted, locale: locale, calendar: calendar, timeZone: calendar.timeZone
                )
            )
        case .months: return date.formatted(style.year().month(.wide))
        case .years: return date.formatted(style.year())
        }
    }
}

public struct TimelineSection: Identifiable {
    public let id: String
    public let heading: String?
    public let photos: [LibraryPresentationIndex.Row]
}

public struct TimelineSectionCache {
    private struct Key: Equatable {
        let revision: UInt64
        let grouping: TimelineGrouping
        let sort: PhotoSort
        let calendar: Calendar
        let locale: Locale
    }

    private var cached: (key: Key, sections: [TimelineSection])?

    public init() {}

    public mutating func sections(
        revision: UInt64,
        grouping: TimelineGrouping,
        sort: PhotoSort,
        calendar: Calendar = .current,
        locale: Locale = .current,
        rows: [LibraryPresentationIndex.Row],
        capturedAt: (LibraryPresentationIndex.Row) -> Date?
    ) -> [TimelineSection] {
        if grouping == .all {
            return [TimelineSection(id: "all", heading: nil, photos: rows)]
        }
        let key = Key(revision: revision, grouping: grouping, sort: sort, calendar: calendar, locale: locale)
        if let cached, cached.key == key {
            return cached.sections
        }
        let grouped = Dictionary(grouping: rows) {
            grouping.date(capturedAt($0), calendar: calendar)
        }
        let sections = grouped.keys.sorted { first, second in
            switch (first, second) {
            case let (first?, second?): sort == .oldest ? first < second : first > second
            case (_?, nil): true
            default: false
            }
        }.map { date in
            TimelineSection(
                id: date?.timeIntervalSince1970.description ?? "unknown",
                heading: grouping.heading(date, calendar: calendar, locale: locale),
                photos: grouped[date] ?? []
            )
        }
        cached = (key, sections)
        return sections
    }
}
