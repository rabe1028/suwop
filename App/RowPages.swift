import SuwopShell
import SwiftUI

@Observable @MainActor final class RowPages<Row: Sendable> {
    typealias Read = @MainActor (_ after: Row?, _ limit: Int64) async throws -> [Row]
    private let size: Int
    private(set) var rows: [Row] = []
    private(set) var hasMore = false
    private(set) var revision = 0
    private(set) var stopped = false
    @ObservationIgnored private var reloads = 0
    @ObservationIgnored private var latest = 0

    init(size: Int = 100) {
        self.size = size
    }

    func reload(_ read: Read) async throws {
        latest += 1
        let reload = latest
        reloads += 1
        defer { reloads -= 1 }
        var next: [Row] = []
        var more = true
        while more, next.isEmpty || next.count < rows.count {
            let page = try await stopping { try await read(next.last, Int64(size)) }
            next += page
            more = page.count == size
        }
        try Task.checkCancellation()
        if reload == latest {
            show(next, hasMore: more)
        }
    }

    func readMore(_ read: Read) async throws {
        guard hasMore, reloads == 0 else { return }
        let current = revision
        let page = try await stopping { try await read(rows.last, Int64(size)) }
        if current == revision {
            show(rows + page, hasMore: page.count == size)
        }
    }

    func resume() {
        stopped = false
    }

    private func stopping(_ read: () async throws -> [Row]) async throws -> [Row] {
        do {
            return try await read()
        } catch {
            stopped = hasMore && !Task.isCancelled
            throw error
        }
    }

    func removeAll() {
        show([], hasMore: false)
    }

    private func show(_ next: [Row], hasMore more: Bool) {
        rows = next
        hasMore = more
        stopped = false
        revision += 1
    }
}

struct MoreRows<Row: Sendable>: View {
    let model: LibraryModel
    let pages: RowPages<Row>
    let read: @MainActor (LibraryQuery, Row?, Int64) async throws -> [Row]

    var body: some View {
        if pages.stopped {
            Button("続きを読み込む") { pages.resume() }.frame(maxWidth: .infinity)
        } else if pages.hasMore {
            ProgressView()
                .frame(maxWidth: .infinity)
                .accessibilityLabel("続きを読み込み中")
                .task(id: pages.revision) {
                    await model.reading { query in try await pages.readMore { try await read(query, $0, $1) } }
                }
        }
    }
}

extension LibraryModel {
    func reading(_ body: @MainActor (LibraryQuery) async throws -> Void) async {
        guard let query else { return }
        do {
            try await body(query)
        } catch {
            if !Task.isCancelled {
                errorMessage = error.userFacingMessage
            }
        }
    }

    func reload<Row: Sendable>(
        _ pages: RowPages<Row>,
        _ read: @MainActor (LibraryQuery, Row?, Int64) async throws -> [Row]
    ) async {
        guard query != nil else { return pages.removeAll() }
        await reading { query in try await pages.reload { try await read(query, $0, $1) } }
    }
}
