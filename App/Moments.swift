import Foundation
import SuwopShell

enum MomentKind: String {
    case days, memories, trips

    var title: String {
        switch self {
        case .days: "最近の日々"
        case .memories: "過去のこの日"
        case .trips: "旅行"
        }
    }

    var most: Int64 {
        self == .days ? 60 : 100
    }

    func read(_ query: LibraryQuery, limit: Int64, now: Date) async throws -> [RecordGroupSummary] {
        switch self {
        case .days: try await query.recentDays(.init(limit: limit))
        case .memories: try await query.organizationRecollections(.init(reference: .init(now)))
        case .trips: try await query.trips(.init(limit: limit))
        }
    }
}

struct MomentLabel: Equatable {
    let title: String
    let detail: String

    /// The catalog has no place names yet. A trip that gets one shows its period below the name.
    init(_ group: RecordGroupSummary, place: String? = nil, now: Date = .now, locale: Locale = .current) {
        let count = "\(group.count.formatted()) 枚"
        let period = Self.period(group.group, now: now, locale: locale)
        switch group.group {
        case let .recollection(date):
            title = "\(Int64(Calendar(identifier: .gregorian).component(.year, from: now)) - date.year) 年前"
            detail = [period, count].compactMap(\.self).joined(separator: "・")
        default:
            title = place ?? period ?? "写真"
            detail = [place == nil ? nil : period, count].compactMap(\.self).joined(separator: "・")
        }
    }

    private static func period(_ group: RecordGroup, now: Date, locale: Locale) -> String? {
        switch group {
        case let .recollection(date):
            return Date(year: date.year, month: date.month, day: date.day)?
                .formatted(Date.FormatStyle(date: .long, time: .omitted, locale: locale))
        case let .days(days):
            guard let first = Date(localDay: days.first), let last = Date(localDay: days.last) else { return nil }
            if first < last {
                return (first ..< last).formatted(Date.IntervalFormatStyle(date: .long, time: .omitted, locale: locale))
            }
            let style = Date.FormatStyle(locale: locale).month().day().weekday()
            return first.formatted(first.gregorianYear == now.gregorianYear ? style : style.year())
        default: return nil
        }
    }
}

extension OrganizationDate {
    init(_ date: Date) {
        let calendar = Calendar(identifier: .gregorian)
        self.init(
            day: Int64(calendar.component(.day, from: date)),
            month: Int64(calendar.component(.month, from: date)),
            timeZone: calendar.timeZone.identifier,
            year: Int64(calendar.component(.year, from: date))
        )
    }
}

private extension Date {
    init?(year: Int64, month: Int64, day: Int64) {
        let components = DateComponents(year: Int(year), month: Int(month), day: Int(day), hour: 12)
        guard let date = Calendar(identifier: .gregorian).date(from: components) else { return nil }
        self = date
    }

    init?(localDay: Int64) {
        self.init(year: localDay / 10000, month: localDay / 100 % 100, day: localDay % 100)
    }
}
