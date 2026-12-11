import Foundation
import SuwopShell

extension LibraryModel {
    func loadThumbnail(_ key: AssetKey, preview: Bool) async throws -> PlatformImage {
        let span = PerformanceTrace.begin(preview ? .previewImage : .thumbnail)
        defer { PerformanceTrace.end(span) }
        return try await fetchThumbnail(self, key, preview)
    }

    static func loadShellThumbnail(
        _ model: LibraryModel,
        _ key: AssetKey,
        _ preview: Bool
    ) async throws -> PlatformImage {
        guard let shell = model.shell else { throw SuwopError("入出力が利用できません。") }
        return try await shell.thumbnail(
            key,
            immich: model.view?.state.immichConnections.first { $0.scope == key.scope },
            amazonConnection: model.view?.state.amazonConnections.first { $0.scope == key.scope },
            preview: preview
        )
    }
}
