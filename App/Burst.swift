import Foundation
import SuwopShell

/// The photos of one burst that the library shows, in the order in which they were taken.
struct Burst {
    let photos: [PhotoTile]
    let representative: Int64?
}

extension LibraryModel {
    private static let tilesPerRead = 512

    /// Nil unless the photo was taken together with others that are still there.
    func burst(of photo: Int64) async throws -> Burst? {
        guard let query else { return nil }
        let found = try await query.burst(.init(id: photo))
        var photos: [PhotoTile] = []
        for start in stride(from: 0, to: found.photos.count, by: Self.tilesPerRead) {
            let ids = found.photos.dropFirst(start).prefix(Self.tilesPerRead)
            photos += try await query.tiles(.init(ids: Array(ids))).tiles
        }
        photos.removeAll { isReadOnly($0.preview.key) }
        guard photos.count > 1, photos.contains(where: { $0.id == photo }) else { return nil }
        return Burst(photos: photos, representative: photos.first { $0.id == found.representative }?.id)
    }
}
