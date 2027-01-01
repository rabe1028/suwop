import SuwopShell
import SwiftUI

struct TrashThumbnail: View {
    @ObservedObject var model: LibraryModel
    let row: TrashRow
    @State private var image: PlatformImage?
    @State private var imageIdentifier = ""

    /// Changes with the access to the photo, which must not stay in sight without it.
    private var identifier: String {
        model.trashImageID(row)
    }

    var body: some View {
        ZStack {
            PhotoPlaceholder()
            if row.verified, imageIdentifier == identifier, let image {
                platformImage(image).resizable().scaledToFill()
            } else if !row.verified || imageIdentifier == identifier {
                UnavailablePhotoSymbol()
            }
        }
        .frame(width: 56, height: 56)
        .clipShape(.rect(cornerRadius: 6))
        .accessibilityHidden(true)
        .task(id: identifier) {
            guard row.verified else { return }
            let asked = identifier
            let loaded = try? await model.trashThumbnail(row.item.identity.key, id: asked as NSString)
            if !Task.isCancelled {
                imageIdentifier = asked
                image = loaded
            }
        }
    }
}

extension LibraryModel {
    func trashImageID(_ row: TrashRow) -> String {
        let key = row.item.identity.key
        let access = shell?.presentationEpoch.revision(for: key) ?? 0
        return "trash|\(row.verified)|\(thumbnailGeneration)|\(access)|\(key.id)|\(row.item.asset.revision)"
    }

    func trashThumbnail(_ key: AssetKey, id: NSString) async throws -> PlatformImage {
        guard let shell else { throw CancellationError() }
        if thumbnails.object(forKey: id) == nil {
            try await thumbnailLoads.consume(id) { [weak self] in try await self?.loadTrashThumbnail(key, id: id) }
        }
        _ = try await shell.ordinaryContent.validate(key, in: .trash, context: shell.beginWorkflow())
        try Task.checkCancellation()
        guard let image = thumbnails.object(forKey: id) else { throw CancellationError() }
        return image
    }

    private func loadTrashThumbnail(_ key: AssetKey, id: NSString) async throws {
        guard let shell else { throw CancellationError() }
        let generation = thumbnailGeneration
        let connection = view?.immichConnections.first { $0.scope == key.scope }
        let image = try await shell.thumbnail(key, immich: connection, in: .trash)
        try Task.checkCancellation()
        guard generation == thumbnailGeneration else { throw CancellationError() }
        thumbnails.setObject(image, forKey: id, cost: decodedCost(image))
    }
}
