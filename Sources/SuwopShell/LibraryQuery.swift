import CSuwop
import Foundation
import os

public protocol WindowReading: Sendable {
    func sectionHint(_ request: PositionOf) async throws -> SectionHint
    func position(_ request: PositionOf) async throws -> PhotoPosition
    func layout(_ request: GalleryLayout) async throws -> WindowLayout
    func sections(_ request: DateSections) async throws -> SectionPage
    func openingSections(_ request: DateSections) async throws -> SectionPage
    func page(_ request: GalleryPage) async throws -> TilePage
    func tiles(_ request: PhotoTiles) async throws -> TilePage
    func delta(_ request: WindowDelta) async throws -> WindowDeltaReply
}

public extension WindowReading {
    func openingSections(_ request: DateSections) async throws -> SectionPage {
        try await sections(request)
    }
}

public final class LibraryQuery: WindowReading {
    let handle: UInt64
    private let reads = LibraryReadQueue()

    private let ownsHandle: Bool

    public convenience init(root: URL) throws {
        try self.init(root: root, ownsHandle: true)
    }

    init(root: URL, ownsHandle: Bool) throws {
        self.ownsHandle = ownsHandle
        handle = root.path.withCString { suwop_open($0) }
        guard handle != 0 else { throw SuwopError("写真一覧を開けません。") }
    }

    deinit {
        if ownsHandle {
            suwop_drop(handle)
        }
    }

    private struct Reply<Value: Decodable>: Decodable {
        let value: Value?
        let catalogSeq: Int64?
    }

    private func submit<Value: Sendable>(
        summary: Bool = false,
        _ work: @escaping @Sendable (UInt64) throws -> Value
    ) async throws -> Value {
        try await withCheckedThrowingContinuation { continuation in
            reads.enqueue(summary: summary) { [self] in
                continuation.resume(with: Result { try work(handle) })
            }
        }
    }

    private func read<Value: Decodable & Sendable>(
        _ kind: UInt32, _ input: some Encodable & Sendable
    ) async throws -> Value {
        try await submit { [self] _ in try readNow(kind, input) }
    }

    func readNow<Value: Decodable & Sendable>(
        _ kind: UInt32, _ input: some Encodable & Sendable
    ) throws -> Value {
        let data = try Wire.encoder().encode(input)
        var length = 0
        let output = data.withUnsafeBytes { bytes in
            suwop_query(handle, kind, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, &length)
        }
        guard let output else { throw SuwopError("写真一覧を取得できません。") }
        defer { suwop_query_free(output, length) }
        guard length <= 256 * 1024 else { throw SuwopError("写真一覧を取得できません。") }
        let reply = try Wire.decoder().decode(Reply<Value>.self, from: Data(bytes: output, count: length))
        guard let value = reply.value else { throw SuwopError("写真一覧を取得できません。") }
        return value
    }

    public func layout(_ request: GalleryLayout) async throws -> WindowLayout {
        try await read(1, request)
    }

    public func sections(_ request: DateSections) async throws -> SectionPage {
        try await read(2, request)
    }

    public func openingSections(_ request: DateSections) async throws -> SectionPage {
        try await read(29, request)
    }

    public func page(_ request: GalleryPage) async throws -> TilePage {
        try await read(3, request)
    }

    public func tiles(_ request: PhotoTiles) async throws -> TilePage {
        try await read(4, request)
    }

    public func sectionHint(_ request: PositionOf) async throws -> SectionHint {
        try await read(28, request)
    }

    public func position(_ request: PositionOf) async throws -> PhotoPosition {
        try await read(5, request)
    }

    public func delta(_ request: WindowDelta) async throws -> WindowDeltaReply {
        try await read(6, request)
    }

    public func photoDetail(_ request: PhotoDetail) async throws -> PhotoInfo {
        try await read(7, request)
    }

    public func viewerPage(_ request: ViewerPage) async throws -> ViewerItems {
        try await read(8, request)
    }

    public func albums(_ request: Albums) async throws -> [AlbumSummary] {
        try await read(9, request)
    }

    public func semanticHits(_ request: SemanticHits) async throws -> [SemanticHit] {
        try await read(10, request)
    }

    public func searchOutline(_ request: SearchOutline) async throws -> SearchOutlineReply {
        try await read(32, request)
    }

    public func suggestions(_ request: SuggestionSearch) async throws -> SuggestionReply {
        try await read(33, request)
    }

    public func mediaKinds(_ request: MediaKindTally) async throws -> MediaKindReply {
        try await read(34, request)
    }

    public func collections(_ request: CollectionLookup) async throws -> [StoredCollection] {
        try await read(35, request)
    }

    public func burst(_ request: BurstLookup) async throws -> BurstReply {
        try await read(50, request)
    }

    public func selectionSummary() async throws -> SelectionCounts {
        try await read(11, [String: String]())
    }

    public func transferTargets() async throws -> [TransferTarget] {
        try await read(12, [String: String]())
    }

    public func receipts(_ request: Receipts) async throws -> [ReceiptSummary] {
        try await read(13, request)
    }

    public func receiptDetail(_ request: ReceiptDetail) async throws -> ReceiptInfo {
        try await read(14, request)
    }

    public func journalPage(_ request: JournalPage) async throws -> [JournalEntry] {
        try await journalWindow(request).rows
    }

    public func journalWindow(_ request: JournalPage) async throws -> JournalWindow {
        try await read(15, request)
    }

    public func trashSummary() async throws -> TrashCounts {
        try await read(16, [String: String]())
    }

    public func trashPage(_ request: TrashPage) async throws -> [TrashRow] {
        try await trashWindow(request).rows
    }

    public func trashWindow(_ request: TrashPage) async throws -> TrashWindow {
        try await read(17, request)
    }

    public func organizationPlaces(_ request: OrganizationPlaces) async throws -> [RecordGroupSummary] {
        try await read(18, request)
    }

    public func organizationDuplicates(_ request: OrganizationDuplicates) async throws -> [RecordGroupSummary] {
        try await read(19, request)
    }

    public func organizationRecollections(_ request: OrganizationRecollections) async throws -> [RecordGroupSummary] {
        try await read(20, request)
    }

    public func organizationRecords(_ request: OrganizationRecords) async throws -> [RecordEntry] {
        try await read(21, request)
    }

    public func photoMap(_ request: PhotoMap) async throws -> [RecordGroupSummary] {
        try await read(40, request)
    }

    public func recentDays(_ request: RecentDays) async throws -> [RecordGroupSummary] {
        try await read(41, request)
    }

    public func trips(_ request: Trips) async throws -> [RecordGroupSummary] {
        try await read(42, request)
    }

    public func assetTiles(_ request: AssetTiles) async throws -> [AssetTile] {
        try await read(43, request)
    }

    public func people(_ request: People) async throws -> [PersonSummary] {
        try await read(44, request)
    }

    public func pinnedAlbums(_ request: PinnedAlbums) async throws -> [PinnedAlbum] {
        try await read(45, request)
    }

    public func sharedIndexPage(after: Int64) async throws -> IndexPage {
        try await read(31, IndexExport(after: after))
    }

    public func rawGaps(_ request: RawGapSearch) async throws -> RawGapPage {
        try await read(30, request)
    }

    public func librarySummary() async throws -> LibraryInfo {
        try await submit(summary: true) { [self] _ in try readNow(22, [String: String]()) }
    }

    public func assetRecord(_ request: AssetRecord) async throws -> AssetReply {
        try await read(23, request)
    }

    public func collectionPage(_ request: CollectionPage) async throws -> [CollectionRow] {
        try await read(24, request)
    }

    public func albumMembers(_ request: AlbumMembers) async throws -> [AlbumMemberKey] {
        try await read(25, request)
    }

    public func viewerAnchor(_ request: ViewerAnchor) async throws -> AnchorReply {
        try await read(26, request)
    }

    public func importReadback(_ request: ImportReadback) async throws -> ImportJournal {
        try await read(27, request)
    }

    public func fixtureCommand(_ action: UInt32, input: String) async throws -> Int64 {
        try await submit { handle in
            guard [247, 248].contains(action), let output = input.withCString({ suwop_call(handle, action, $0) }) else {
                throw SuwopError("測定を開始できません。")
            }
            defer { suwop_free(output) }
            let reply = try Wire.decoder().decode(Reply<Bool>.self, from: Data(String(cString: output).utf8))
            guard reply.value == true, let seq = reply.catalogSeq else { throw SuwopError("測定に失敗しました。") }
            return seq
        }
    }
}

/// The catalog serializes cold scope counts. Let subsequent summaries wait
/// outside the three reader slots, so a gallery page can still run. Each
/// summary reads its own snapshot, including the current access grant.
final class LibraryReadQueue: Sendable {
    private struct Tail: Sendable {
        weak var summary: Operation?
    }

    private let tail = OSAllocatedUnfairLock(initialState: Tail())
    private let queue = OperationQueue()
    private let workers = DispatchQueue(label: "jp.rabe1028.suwop.query", qos: .userInitiated, attributes: .concurrent)

    init() {
        queue.maxConcurrentOperationCount = 3
        queue.underlyingQueue = workers
        queue.qualityOfService = .userInitiated
    }

    func enqueue(summary: Bool, _ work: @escaping @Sendable () -> Void) {
        let operation = BlockOperation(block: work)
        if summary {
            tail.withLock { previous in
                if let last = previous.summary, !last.isFinished {
                    operation.addDependency(last)
                }
                previous.summary = operation
            }
        }
        queue.addOperation(operation)
    }
}
