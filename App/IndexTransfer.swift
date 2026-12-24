import Foundation
import Photos
import SuwopShell

/// Perform synchronous PhotoKit ID translation and file reads off MainActor.
/// Never fall back to content matching when resolving a foreign identifier.
actor IndexTransfer {
    struct Output: Sendable {
        let url: URL
        let code: String
        let count: Int
    }

    typealias Progress = @MainActor @Sendable (Int) -> Void

    private func check() throws {
        try Task.checkCancellation()
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
            throw SuwopError("写真へのフルアクセスが必要です。")
        }
    }

    func export(_ query: LibraryQuery, progress: Progress) async throws -> Output {
        var next: Int64? = 0
        var rows = [String: String]()
        while let after = next {
            try check()
            let page = try await query.sharedIndexPage(after: after)
            next = page.more
            guard !page.rows.isEmpty else { continue }
            let mappings = PHPhotoLibrary.shared().cloudIdentifierMappings(forLocalIdentifiers: page.rows.map(\.local))
            for row in page.rows {
                if let cloud = try? mappings[row.local]?.get() {
                    rows[cloud.archivalStringValue] = row.stamp
                }
            }
            await progress(rows.count)
        }
        try check()
        let archive = try IndexArchive.seal(rows)
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("Suwop-\(UUID().uuidString).suwopindex")
        try check()
        try archive.data.write(to: url, options: .atomic)
        return Output(url: url, code: archive.code, count: rows.count)
    }

    private func load(_ url: URL, code: String) throws -> [String: String] {
        let scoped = url.startAccessingSecurityScopedResource()
        defer {
            if scoped {
                url.stopAccessingSecurityScopedResource()
            }
        }
        guard try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else {
            throw SuwopError("ファイルを選択してください。")
        }
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        let data = try file.read(upToCount: IndexArchive.limit + 1) ?? Data()
        return try IndexArchive.open(data, code: code.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    func apply(_ url: URL, code: String, runtime: RustRuntime, progress: Progress) async throws {
        try check()
        let rows = try load(url, code: code)
        let ids = Array(rows.keys)
        for start in stride(from: 0, to: ids.count, by: 128) {
            try check()
            let end = min(start + 128, ids.count)
            let clouds = ids[start ..< end].compactMap { PHCloudIdentifier(archivalStringValue: $0) }
            let mappings = PHPhotoLibrary.shared().localIdentifierMappings(forSynced: clouds)
            let batch = clouds.compactMap { cloud -> IndexTicket? in
                guard let local = try? mappings[cloud]?.get(), let stamp = rows[cloud.archivalStringValue]
                else { return nil }
                return IndexTicket(local: local, stamp: stamp)
            }
            if !batch.isEmpty {
                try await commit(batch, clear: false, runtime: runtime)
            }
            await progress(end)
        }
    }

    func commit(_ rows: [IndexTicket], clear: Bool, runtime: RustRuntime) async throws {
        try check()
        let requests = try await runtime.update(.object([
            "type": .string("sharedIndex"), "rows": .from(rows), "clear": .bool(clear),
        ]))
        guard requests.isEmpty, try await runtime.snapshot().view.error == nil else {
            throw SuwopError("写真一覧の更新後にもう一度試してください。")
        }
    }
}
