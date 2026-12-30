import SuwopShell

struct ViewerRequest: Identifiable {
    enum Source {
        case library
        case matching(BrowserOptions)
        case listed([PhotoTile])
        case review

        static func album(_ key: AlbumKey) -> Self {
            .matching(.init(filter: .all, query: "", sort: .newest, source: .album(key)))
        }
    }

    let key: AssetKey
    var tile: PhotoTile?
    var source = Source.library
    var navigation: GalleryNavigation?

    var id: String {
        key.id
    }
}

extension ViewerRequest {
    init(_ tile: PhotoTile, source: Source = .library, navigation: GalleryNavigation? = nil) {
        self.init(key: tile.preview.key, tile: tile, source: source, navigation: navigation)
    }
}

extension ViewerRequest.Source {
    var isReview: Bool {
        if case .review = self {
            return true
        }
        return false
    }

    var list: [PhotoTile]? {
        if case let .listed(tiles) = self {
            return tiles
        }
        return nil
    }

    func specification(library: BrowserOptions?) -> BrowserOptions {
        let everything = BrowserOptions(filter: .all, query: "", sort: .newest)
        switch self {
        case .library: return library ?? everything
        case let .matching(spec): return spec
        case .listed, .review: return everything
        }
    }
}
