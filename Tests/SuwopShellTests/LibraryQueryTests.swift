import Foundation
import os
@testable import SuwopShell
import Testing

struct LibraryQueryTests {
    @Test func waitingSummariesLeaveRoomForPageReads() {
        let queue = LibraryReadQueue()
        let gate = DispatchSemaphore(value: 0)
        let started = DispatchSemaphore(value: 0)
        let page = DispatchSemaphore(value: 0)
        let finished = DispatchGroup()
        let order = OSAllocatedUnfairLock(initialState: [Int]())

        for index in 0 ..< 3 {
            finished.enter()
            queue.enqueue(summary: true) {
                defer { finished.leave() }
                order.withLock { $0.append(index) }
                started.signal()
                gate.wait()
            }
        }
        #expect(started.wait(timeout: .now() + 5) == .success)
        queue.enqueue(summary: false) { page.signal() }
        #expect(page.wait(timeout: .now() + 5) == .success)
        #expect(order.withLock { $0 } == [0])
        for _ in 0 ..< 3 {
            gate.signal()
        }
        #expect(finished.wait(timeout: .now() + 5) == .success)
        #expect(order.withLock { $0 } == [0, 1, 2])
    }

    @Test func emptyLibraryRepliesDecodeThroughRust() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let query = try LibraryQuery(root: root)
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        let cursor = Cursor(id: 1, instant: 100)
        let viewer = try await query.viewerPage(.init(after: 8, before: 8, cursor: cursor, spec: spec))
        #expect(viewer.items.isEmpty)
        let albums = try await query.albums(.init(limit: 200))
        #expect(albums.isEmpty)
        let summary = try await query.selectionSummary()
        #expect(summary.photos == 0)
        let targets = try await query.transferTargets()
        #expect(targets.count == 2)
        let receipts = try await query.receipts(.init(limit: 100))
        #expect(receipts.isEmpty)
        let receipt = try await query.receiptDetail(.init(id: "missing"))
        #expect(receipt.receipt == nil)
        for family in HistoryFamily.allCases {
            let history = try await query.journalPage(.init(family: family, limit: 100))
            #expect(history.isEmpty)
        }
        let trash = try await query.trashSummary()
        #expect(trash.scopes.isEmpty)
        #expect(trash.verified == nil)
        let scope = GalleryDestinationKey(provider: .immich, scope: "empty")
        let items = try await query.trashPage(.init(limit: 200, scope: scope))
        #expect(items.isEmpty)
        let places = try await query.organizationPlaces(.init(limit: 100))
        #expect(places.isEmpty)
        let duplicates = try await query.organizationDuplicates(.init(limit: 100))
        #expect(duplicates.isEmpty)
        let date = OrganizationDate(day: 1, month: 1, timeZone: "UTC", year: 2026)
        let dates = try await query.organizationRecollections(.init(reference: date))
        #expect(dates.isEmpty)
        let records = try await query.organizationRecords(.init(group: .place(.init(cell: 0)), limit: 100))
        #expect(records.isEmpty)
        let members = try await query.assetTiles(.init(keys: [.init(provider: .apple, scope: "empty", assetID: "one")]))
        #expect(members.isEmpty)
        await #expect(throws: SuwopError.self) { try await query.assetTiles(.init(keys: [])) }
        let library = try await query.librarySummary()
        #expect(library.scopes.isEmpty)
        let asset = try await query.assetRecord(.init(key: .init(provider: .apple, scope: "empty", assetID: "one")))
        #expect(asset.asset == nil)
        await #expect(throws: SuwopError.self) { try await query.albums(.init(limit: 201)) }
    }

    @Test func missingCollectionMembersAndViewerAnchorAreEmpty() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let query = try LibraryQuery(root: root)
        let scope = GalleryDestinationKey(provider: .immich, scope: "empty")
        let level = try await query.collectionPage(.init(limit: 1, scope: scope))
        #expect(level.isEmpty)
        let album = AlbumKey(provider: .immich, scope: "empty", albumID: "missing")
        let members = try await query.albumMembers(.init(key: album, limit: 1))
        #expect(members.isEmpty)
        let key = AssetKey(provider: .immich, scope: "empty", assetID: "missing")
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        let anchor = try await query.viewerAnchor(.init(grouping: .all, key: key, spec: spec))
        #expect(anchor.cursor == nil)
        #expect(anchor.position == nil)
    }

    @Test func receiptAndPickerCursorsKeepWireUnitsAndIdentity() throws {
        let data = Data(#"{"createdAt":1780000000,"id":"a"}"#.utf8)
        let receipt = try Wire.decoder().decode(ReceiptCursor.self, from: data)
        #expect(receipt.createdAt.timeIntervalSince1970 == 1_780_000_000)
        let key = AlbumKey(provider: .apple, scope: "apple", albumID: "album")
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest, source: .albumCandidates(key))
        let request = GalleryPage(anchor: Cursor(id: 7, ordinal: 18), grouping: .all, limit: 2, skip: 0, spec: spec)
        let decoded = try Wire.decoder().decode(GalleryPage.self, from: Wire.encoder().encode(request))
        #expect(decoded.anchor.ordinal == 18)
        guard case let .albumCandidates(album) = decoded.spec.source else {
            Issue.record("Missing picker source")
            return
        }
        #expect(album.albumID == key.albumID)
    }

    @Test func semanticRowsWithOnePhotoRetainDistinctAssets() throws {
        let rows = ["first", "second"].map { id in
            let key = AssetKey(provider: .immich, scope: "remote", assetID: id)
            let tile = PhotoTile(
                badges: 0,
                cursor: Cursor(id: 7),
                id: 7,
                memberCount: 2,
                presence: .unverified,
                preview: .init(cacheId: "cache", key: key, revision: "1"),
                selected: false
            )
            return SemanticHit(asset: key, distance: 0, tile: tile)
        }
        let decoded = try Wire.decoder().decode([SemanticHit].self, from: Wire.encoder().encode(rows))
        #expect(decoded.map(\.tile.id) == [7, 7])
        #expect(decoded.map(\.asset.assetID) == ["first", "second"])
    }
}
