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

enum OrganizationGroupReference {
    case group(RecordGroupSummary, String)
    case person(String)

    func person(in people: OrganizationPeopleView?) -> OrganizationPersonGroup? {
        guard case let .person(id) = self else { return nil }
        return people?.groups.first { $0.id == id }
    }
}

extension RecordGroupSummary {
    var identifier: String {
        switch group {
        case let .duplicate(value): value.signature
        case let .recollection(date): String(date.year)
        case let .place(value): String(value.cell)
        }
    }
}
