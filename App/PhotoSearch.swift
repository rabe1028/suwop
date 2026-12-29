import Foundation

struct LocalDay: Hashable {
    let number: Int64
    let zone: String

    init(of date: Date = Date(), in zone: TimeZone = .current) {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let parts = calendar.dateComponents([.year, .month, .day], from: date)
        number = Int64((parts.year ?? 1) * 10000 + (parts.month ?? 1) * 100 + (parts.day ?? 1))
        self.zone = zone.identifier
    }
}
