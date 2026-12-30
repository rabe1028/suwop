import Foundation
import SuwopShell

extension LibraryModel {
    func loadThumbnail(_ key: AssetKey, preview: Bool, framing: PhotoFraming) async throws -> PlatformImage {
        let span = PerformanceTrace.begin(preview ? .previewImage : .thumbnail)
        defer { PerformanceTrace.end(span) }
        return try await fetchThumbnail(self, key, preview, framing)
    }

    static func loadShellThumbnail(
        _ model: LibraryModel,
        _ key: AssetKey,
        _ preview: Bool,
        _ framing: PhotoFraming
    ) async throws -> PlatformImage {
        guard let shell = model.shell else { throw SuwopError("入出力が利用できません。") }
        return try await shell.thumbnail(
            key,
            immich: model.view?.immichConnections.first { $0.scope == key.scope },
            amazonConnection: model.view?.amazonConnections.first { $0.scope == key.scope },
            preview: preview,
            framing: framing
        )
    }
}
