import Foundation
import SuwopShell

extension LibraryModel {
    func browseOrganizationPeople() {
        send(["type": .string("browseOrganizationPeople")])
    }

    func endOrganizationBrowse() {
        queueOrganizationNavigation(["type": .string("endOrganizationBrowse")])
    }

    func refreshOrganization(now: Date = Date()) {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let date = calendar.dateComponents([.year, .month, .day], from: now)
        guard let year = date.year, let month = date.month, let day = date.day else { return }
        queueOrganizationNavigation([
            "type": .string("browseOrganization"),
            "reference": .object([
                "year": .number(Double(year)), "month": .number(Double(month)),
                "day": .number(Double(day)), "timeZone": .string(calendar.timeZone.identifier),
            ]),
        ])
    }

    func organizationMemberIsCurrent(_ member: OrganizationMember) async -> Bool {
        guard let row = try? await query?.assetRecord(.init(key: member.key)) else { return false }
        return row.asset?.revision == member.revision
    }
}

extension OrganizationPeopleView {
    func person(_ id: String) -> OrganizationPersonGroup? {
        groups.first { $0.id == id }
    }
}

extension OrganizationPersonGroup {
    var title: String {
        name.isEmpty ? "名前のない人物" : name
    }
}

extension BrowserOptions {
    static func records(_ group: RecordGroup) -> Self {
        .init(filter: .all, query: "", sort: .newest, source: .records(group))
    }
}

extension RecordGroupSummary {
    var identifier: String {
        switch group {
        case let .duplicate(value): value.signature
        case let .recollection(date): String(date.year)
        case let .place(value): String(value.cell)
        case let .mapCell(value): "\(value.level)-\(value.row)-\(value.column)"
        case let .nearby(value): "\(value.latitude),\(value.longitude)"
        case let .days(value): "\(value.first)-\(value.last)"
        case let .assets(value): value.ids.map(String.init).joined(separator: "-")
        }
    }
}
