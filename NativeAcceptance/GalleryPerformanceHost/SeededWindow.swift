import Foundation
import SuwopShell

extension LibraryQuery {
    static func seeded(_ directory: URL, count: Int) async throws -> LibraryQuery {
        try await Task.detached {
            let query = try LibraryQuery(root: directory.appendingPathComponent("Window"))
            let data = try JSONSerialization.data(withJSONObject: ["count": count, "zone": TimeZone.current.identifier])
            guard let input = String(data: data, encoding: .utf8) else { throw SuwopError("Invalid fixture") }
            _ = try await query.fixtureCommand(247, input: input)
            return query
        }.value
    }
}

extension LibraryQuery {
    static func probeQueries(count: Int) async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let query = try LibraryQuery(root: root)
        let input = #"{"count":\#(count),"zone":"UTC","queries":true}"#
        _ = try await query.fixtureCommand(247, input: input)
        try await query.checkPages()
    }

    private func checkPages() async throws {
        var spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        let layout = try await layout(.init(grouping: .all, spec: spec))
        let sections = try await sections(.init(grouping: .all, limit: 1, spec: spec))
        guard let anchor = sections.sections.first?.start else { throw SuwopError("Missing section") }
        let page = try await page(.init(anchor: anchor, grouping: .all, limit: 20, skip: 0, spec: spec))
        let tiles = try await tiles(.init(ids: page.tiles.map(\.id)))
        let position = try await position(.init(cursor: anchor, grouping: .all, spec: spec))
        _ = try await delta(.init(grouping: .all, since: layout.seq, spec: spec))
        let photo = try await photoDetail(.init(id: anchor.id))
        let viewer = try await viewerPage(.init(after: 8, before: 8, cursor: anchor, spec: spec))
        let albums = try await albums(.init(limit: 100))
        guard let album = albums.first, let key = photo.members.first?.key else { throw SuwopError("Missing fixture") }
        let asset = try await assetRecord(.init(key: key))
        let hits = try await semanticHits(.init(limit: 20, modelKey: "fixture", vector: [1, 0]))
        guard (1 ... 20).contains(hits.count), asset.asset != nil else { throw SuwopError("Invalid hit resolution") }
        print(
            "Gallery \(layout.total) sections \(sections.sections.count) tiles \(tiles.tiles.count) index \(position.index) delta decoded"
        )
        print(
            "Members \(photo.members.count) viewer \(viewer.items.count) albums \(albums.count) semantic \(hits.count) asset decoded"
        )
        for source in [WindowSource.album(album.key), .albumCandidates(album.key)] {
            spec.source = source
            let result = try await self.layout(.init(grouping: .all, spec: spec))
            let starts = try await self.sections(.init(grouping: .all, limit: 1, spec: spec))
            guard let first = starts.sections.first?.start else { throw SuwopError("Missing album section") }
            let rows = try await self.page(.init(anchor: first, grouping: .all, limit: 10, skip: 0, spec: spec))
            print("Album window \(result.total) rows \(rows.tiles.count)")
        }
        spec.source = nil
        spec.query = "IMG_00"
        let text = try await self.layout(.init(grouping: .all, spec: spec))
        print("Text \(text.total)")
        try await checkSummaries()
    }

    private func checkSummaries() async throws {
        let selection = try await selectionSummary()
        let targets = try await transferTargets()
        let receipts = try await receipts(.init(limit: 100))
        guard let id = receipts.first?.id else { throw SuwopError("Missing receipt") }
        let detail = try await receiptDetail(.init(id: id))
        let history = try await journalPage(.init(family: .metadata, limit: 10))
        let trash = try await trashSummary()
        let scope = GalleryDestinationKey(provider: .immich, scope: "immich")
        let items = try await trashPage(.init(limit: 100, scope: scope))
        let library = try await librarySummary()
        let places = try await organizationPlaces(.init(limit: 100))
        let duplicates = try await organizationDuplicates(.init(limit: 100))
        let date = OrganizationDate(day: 1, month: 1, timeZone: "UTC", year: 2026)
        let dates = try await organizationRecollections(.init(reference: date))
        guard let group = places.first?.group, detail.receipt?.id == id else { throw SuwopError("Missing detail") }
        let records = try await organizationRecords(.init(group: group, limit: 100))
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest, source: .records(group))
        guard try await layout(.init(grouping: .all, spec: spec)).total > 0 else {
            throw SuwopError("Missing group section")
        }
        print(
            "Selection \(selection.photos) targets \(targets.count) receipts \(receipts.count) blockers \(detail.moveBlockers.count)"
        )
        print(
            "History \(history.count) trash scopes \(trash.scopes.count) items \(items.count) scopes \(library.scopes.count)"
        )
        print("Places \(places.count) duplicates \(duplicates.count) dates \(dates.count) records \(records.count)")
        print("SUWOP_QUERIES_OK")
    }
}
