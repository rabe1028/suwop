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

    public func photo(in page: [UnifiedPhoto]) -> UnifiedPhoto? {
        page.first { photo in photo.assets.contains { $0.key == anchor } }
            ?? page.first { photo in photo.assets.contains { members.contains($0.key) } }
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

public extension LibraryQuery {
    func successor(of cursor: Cursor, spec: BrowserOptions) async throws -> PhotoTile? {
        let forward = try await viewerPage(.init(after: 1, before: 0, cursor: cursor, spec: spec))
        if let next = forward.items.first {
            return next
        }
        return try await viewerPage(.init(after: 0, before: 1, cursor: cursor, spec: spec)).items.last
    }
}
