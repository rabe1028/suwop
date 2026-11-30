/// Presentation cursor over groups already identified by Rust. Remembering the
/// last group lets a viewer keep displaying a surviving member after a refresh;
/// this never decides identity, changes preview selection or writes a photo.
public struct PhotoViewerCursor: Sendable {
    public private(set) var anchor: AssetKey
    private var members: Set<AssetKey>

    public init(anchor: AssetKey) {
        self.anchor = anchor
        members = [anchor]
    }

    public func photo(in index: LibraryPresentationIndex) -> UnifiedPhoto? {
        let position = index.catalogPosition(for: anchor)
            ?? members.lazy.compactMap { index.catalogPosition(for: $0) }.min()
        return position.map { index.catalogPhoto(at: $0) }
    }

    public mutating func remember(_ photo: UnifiedPhoto) {
        members = Set(photo.assets.map(\.key))
        if !members.contains(anchor), let surviving = photo.assets.first?.key {
            anchor = surviving
        }
    }

    public mutating func point(to key: AssetKey, in photo: UnifiedPhoto) {
        anchor = key
        remember(photo)
    }
}

public struct PhotoViewerPages: RandomAccessCollection, Sendable {
    public static let empty = Self(photos: [], position: 0)
    private let photos: [UnifiedPhoto]
    private let appended: UnifiedPhoto?
    public let position: Int

    init(photos: [UnifiedPhoto], appended: UnifiedPhoto? = nil, position: Int) {
        self.photos = photos
        self.appended = appended
        self.position = position
    }

    public var startIndex: Int {
        0
    }

    public var endIndex: Int {
        photos.count + (appended == nil ? 0 : 1)
    }

    public subscript(index: Int) -> UnifiedPhoto {
        if index == photos.count, let appended {
            return appended
        }
        return photos[index]
    }
}
