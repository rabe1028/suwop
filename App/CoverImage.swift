import SuwopShell
import SwiftUI

struct CoverImage: View {
    @ObservedObject var model: LibraryModel
    let cover: PreviewRef?
    @State private var image: PlatformImage?
    @State private var imageIdentifier = ""

    private var identifier: String {
        cover.map { model.tileID($0, framing: .square) } ?? ""
    }

    private var raster: PlatformImage? {
        guard let cover else { return nil }
        if imageIdentifier == identifier {
            return image
        }
        return model.cachedImage(cover.key, identifier as NSString, model.thumbnails)
    }

    var body: some View {
        PhotoPlaceholder()
            .overlay {
                if let raster {
                    platformImage(raster).resizable().scaledToFill()
                } else {
                    Image(systemName: "photo").foregroundStyle(.secondary)
                }
            }
            .clipped()
            .accessibilityHidden(true)
            .task(id: identifier) {
                let identifier = identifier
                guard let cover else { return }
                let loaded = try? await model.thumbnail(cover, framing: .square)
                if !Task.isCancelled, identifier == self.identifier {
                    imageIdentifier = identifier
                    image = loaded
                }
            }
    }
}

struct CoverCard: View {
    let model: LibraryModel
    let cover: PreviewRef?
    let title: String
    let detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            CoverImage(model: model, cover: cover)
                .aspectRatio(1, contentMode: .fit)
                .clipShape(.rect(cornerRadius: 12))
            Text(title).font(.subheadline.weight(.semibold)).lineLimit(2)
            Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(2)
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}
