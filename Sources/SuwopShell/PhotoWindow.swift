import Foundation
import Observation

@Observable @MainActor public final class PhotoWindow {
    public struct Band: Identifiable {
        public let id: Int
        public let section: DateSection
        public let end: Int
    }

    struct Page: Hashable {
        let band: Int
        let offset: Int
    }

    public private(set) var layout: WindowLayout?
    public private(set) var bands: [Band] = []
    public private(set) var failure: String?
    public private(set) var rowsApplied = 0
    private(set) var pages: [Page: [PhotoTile]] = [:]
    private let query: any WindowReading
    private let request: GalleryLayout
    private let precache: @MainActor ([PreviewRef], Bool) -> Void
    private let preloadFirstRow: Bool
    private let measured: @MainActor (Double) -> Void
    @ObservationIgnored private var after: Cursor?
    @ObservationIgnored private var visible: [Int] = []
    @ObservationIgnored private var warming: [Page: [PreviewRef]] = [:]
    @ObservationIgnored private var fetching = Set<Page>()
    @ObservationIgnored private var wanted: [Page] = []
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var loading = false
    @ObservationIgnored private var pendingSeq: Int64 = -1
    @ObservationIgnored private var extending = false
    public static let columns = 4

    public init(
        query: any WindowReading,
        request: GalleryLayout,
        preloadFirstRow: Bool = true,
        precache: @escaping @MainActor ([PreviewRef], Bool) -> Void = { _, _ in },
        measured: @escaping @MainActor (Double) -> Void = { _ in }
    ) {
        self.query = query
        self.request = request
        self.preloadFirstRow = preloadFirstRow
        self.precache = precache
        self.measured = measured
    }

    public private(set) var width = 4
    public var grouping: Grouping {
        request.grouping
    }

    public func resize(_ columns: Int) {
        guard columns > 0, width != columns else { return }
        width = columns
        if layout != nil {
            Task { await reload() }
        }
    }

    public func row(for cursor: Cursor) async -> Int? {
        guard let seq = layout?.seq else { return nil }
        let version = generation
        var lookup = PositionOf(cursor: cursor, grouping: grouping, spec: request.spec)
        var key: Int64?
        if grouping != .all {
            guard let hint = try? await query.sectionHint(lookup), hint.seq == seq else { return nil }
            key = hint.key
        }
        while generation == version, layout?.seq == seq, !Task.isCancelled {
            if let band = bands.first(where: { $0.section.key == key }) {
                lookup.anchors = [band.section.start] + band.section.anchors
                guard let position = try? await query.position(lookup),
                      generation == version, layout?.seq == seq, position.seq == seq,
                      position.section == key, position.index < band.section.count else { return nil }
                return band.id + 1 + Int(position.index) / width
            }
            guard let after else { return nil }
            let count = bands.count
            guard let next = try? await query.sections(.init(
                after: after, grouping: grouping, limit: 64, spec: request.spec
            )), next.seq == seq, generation == version, layout?.seq == seq,
            !next.sections.isEmpty else { return nil }
            // A scroll prefetch may have advanced the same cursor while suspended.
            if bands.count == count {
                append(next)
                schedule()
            }
        }
        return nil
    }

    public var rowCount: Int {
        let loaded = bands.last?.end ?? 0
        guard after != nil, let layout else { return loaded }
        let remaining = Int(layout.total) - bands.reduce(0) { $0 + Int($1.section.count) }
        return loaded + (remaining + width - 1) / width + Int(layout.sections) - bands.count
    }

    public func band(at row: Int) -> Band? {
        bands.last { $0.id <= row && row < $0.end }
    }

    private func page(at row: Int, column: Int = 0) -> Page? {
        guard let band = band(at: row), row > band.id else { return nil }
        let index = (row - band.id - 1) * width + column
        guard index < band.section.count else { return nil }
        return Page(band: band.id, offset: index / 256 * 256)
    }

    public func tile(row: Int, column: Int) -> PhotoTile? {
        guard let key = page(at: row, column: column), let tiles = pages[key] else { return nil }
        let index = (row - key.band - 1) * width + column - key.offset
        return tiles.indices.contains(index) ? tiles[index] : nil
    }

    public var visibleTile: PhotoTile? {
        for row in visible {
            if let tile = tile(row: row, column: 0) {
                return tile
            }
        }
        return nil
    }

    private func append(_ page: SectionPage) {
        for section in page.sections {
            let start = bands.last?.end ?? 0
            bands.append(Band(id: start, section: section, end: start + 1 + (Int(section.count) + width - 1) / width))
        }
        after = page.next
    }

    public func close() {
        generation += 1
        clearPages()
        layout = nil
        bands = []
        after = nil
        visible = []
    }

    public func reload() async {
        guard !loading, !Task.isCancelled else { return }
        loading = true
        generation += 1
        fetching.removeAll()
        let version = generation
        defer { loading = false }
        do {
            // A later publication can cancel the initiating refresh task.
            // Once started, the window owns the reload until close or commit.
            while generation == version {
                let result = try await query.layout(request)
                let first = try await query.sections(DateSections(
                    grouping: request.grouping,
                    limit: 16,
                    spec: request.spec
                ))
                guard generation == version else { return }
                guard result.seq == first.seq, result.seq >= pendingSeq else { continue }
                clearPages()
                layout = result
                bands = []
                append(first)
                failure = nil
                if preloadFirstRow, visible.isEmpty {
                    visible = [1]
                }
                schedule(publishingLayout: true)
                return
            }
        } catch { failure = error.userFacingMessage }
    }

    public func approach(_ row: Int) {
        guard !extending, after != nil, row + 128 >= (bands.last?.end ?? 0) else { return }
        extending = true
        let version = generation
        Task {
            defer { extending = false }
            do {
                while let cursor = after, row + 128 >= (bands.last?.end ?? 0) {
                    let count = bands.count
                    let result = try await query.sections(DateSections(
                        after: cursor, grouping: request.grouping, limit: 16, spec: request.spec
                    ))
                    guard generation == version else { return }
                    guard result.seq == layout?.seq else { await reload()
                        return
                    }
                    guard count == bands.count else { continue }
                    append(result)
                    schedule()
                }
            } catch { failure = error.userFacingMessage }
        }
    }

    public func show(_ rows: [Int]) {
        visible = rows.sorted()
        schedule()
    }

    private func schedule(publishingLayout: Bool = false) {
        guard !loading || publishingLayout else { return }
        updatePrecache()
        guard let first = visible.first, let last = visible.last else {
            wanted = []
            return
        }
        approach(last)
        var next: [Page] = []
        for row in visible + [last + 1, last + 64, first - 1, first - 64] {
            for column in 0 ..< width {
                if let key = page(at: row, column: column), !next.contains(key) {
                    next.append(key)
                }
            }
        }
        wanted = Array(next.prefix(16))
        pump()
    }

    private func pump() {
        for key in wanted where pages[key] == nil && !fetching.contains(key) {
            // The next scroll event can supersede speculative pages. Prioritize
            // the visible page and leave reader slots for layout and selection.
            guard fetching.isEmpty, let band = band(at: key.band) else { return }
            fetching.insert(key)
            let version = generation
            let anchor = key.offset / 4096
            let input = GalleryPage(
                anchor: anchor == 0 ? band.section.start : band.section.anchors[anchor - 1],
                grouping: request.grouping,
                limit: 256,
                section: band.section.key,
                skip: Int64(key.offset % 4096),
                spec: request.spec
            )
            Task { await fetch(input, key: key, version: version) }
        }
    }

    private func fetch(_ input: GalleryPage, key: Page, version: Int) async {
        guard generation == version else { return }
        let start = ProcessInfo.processInfo.systemUptime
        do {
            let page = try await query.page(input)
            measured((ProcessInfo.processInfo.systemUptime - start) * 1000)
            guard version == generation else { return }
            fetching.remove(key)
            guard page.seq == layout?.seq else { await reload()
                return
            }
            if wanted.contains(key) {
                if pages.count >= 16, let victim = pages.keys.filter({ !wanted.contains($0) }).max(by: {
                    distance($0) < distance($1)
                }) {
                    remove(victim)
                }
                pages[key] = page.tiles
                updatePrecache()
            }
            pump()
        } catch {
            guard version == generation else { return }
            fetching.remove(key)
            failure = error.userFacingMessage
        }
    }

    private var isGallery: Bool {
        if request.spec.source == nil {
            return true
        }
        if case .gallery = request.spec.source {
            return true
        }
        return false
    }

    private func distance(_ key: Page) -> Int {
        abs(key.band + key.offset / width - (visible.first ?? 0))
    }

    /// Keep the metadata page cache independent of native image demand.
    /// Reuse overlapping 32-tile blocks as the viewport moves.
    private func updatePrecache() {
        var needed = Set<Page>()
        if let first = visible.first, let last = visible.last {
            for row in visible + [first - 1, last + 1, last + 2] {
                guard let band = band(at: row), row > band.id else { continue }
                let start = (row - band.id - 1) * width
                let end = min(start + width, Int(band.section.count))
                for offset in stride(from: start / 32 * 32, to: end, by: 32) {
                    needed.insert(Page(band: band.id, offset: offset))
                }
            }
        }
        for block in Array(warming.keys) where !needed.contains(block) {
            release(block)
        }
        for block in needed where warming[block] == nil {
            let page = Page(band: block.band, offset: block.offset / 256 * 256)
            guard let tiles = pages[page] else { continue }
            let refs = tiles.dropFirst(block.offset - page.offset).prefix(32).map(\.preview)
            guard !refs.isEmpty else { continue }
            warming[block] = refs
            precache(refs, true)
        }
    }

    private func release(_ block: Page) {
        if let refs = warming.removeValue(forKey: block) {
            precache(refs, false)
        }
    }

    private func remove(_ key: Page) {
        pages[key] = nil
        for block in Array(warming.keys) where block.band == key.band && block.offset / 256 == key.offset / 256 {
            release(block)
        }
    }

    private func clearPages() {
        for key in Array(pages.keys) {
            remove(key)
        }
        fetching.removeAll()
        wanted = []
    }

    public func refresh(sinceLayoutBelow seq: Int64) async {
        pendingSeq = max(pendingSeq, seq)
        guard !loading, let since = layout?.seq, since < seq else { return }
        let version = generation
        let visiblePages = visible.flatMap { row in (0 ..< width).compactMap { page(at: row, column: $0) } }
        // Pages that finish loading during the query were not in its input.
        let keys = Set(visiblePages.filter { pages[$0] != nil })
        let ids = keys.flatMap { pages[$0]?.map(\.id) ?? [] }
        guard ids.count <= 512 else { await reload()
            return
        }
        do {
            let reply = try await query.delta(WindowDelta(
                grouping: request.grouping, since: since, spec: request.spec, visible: ids
            ))
            // Resizing can start a reload without changing the published
            // sequence. A late row patch must not supersede that layout.
            guard generation == version, layout?.seq == since else {
                if !loading, let current = layout?.seq, current < seq {
                    await reload()
                }
                return
            }
            switch reply {
            case let .unchanged(change): layout?.seq = change.seq
            case .layout: await reload()
            case let .rows(change):
                await patch(change, keys: keys)
            }
        } catch { failure = error.userFacingMessage }
    }

    private func patch(_ change: WindowDeltaReplyRowsData, keys: Set<Page>) async {
        guard change.removed.isEmpty, isGallery else { await reload()
            return
        }
        generation += 1
        fetching.removeAll()
        let updates = Dictionary(uniqueKeysWithValues: change.tiles.map { ($0.id, $0) })
        for key in Array(pages.keys) {
            guard keys.contains(key), let old = pages[key] else { remove(key)
                continue
            }
            let patched = old.map { updates[$0.id] ?? $0 }
            remove(key)
            pages[key] = patched
        }
        layout?.seq = change.seq
        rowsApplied += 1
        schedule()
    }
}
