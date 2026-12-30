public struct SelectionSweep {
    public struct Change {
        public let tiles: [PhotoTile]
        public let selected: Bool
    }

    /// An album offers each copy of a photo by itself.
    private struct Choice: Hashable {
        let photo: Int64
        let copy: AssetKey?

        init(_ tile: PhotoTile) {
            photo = tile.id
            copy = tile.candidate
        }
    }

    private let start: Int
    private let selects: Bool
    private var covered: [Int: PhotoTile] = [:]
    /// The library answers later than the finger moves, so only the first look at a photo counts.
    private var wasSelected: [Choice: Bool] = [:]

    public init(start: Int, selects: Bool) {
        self.start = start
        self.selects = selects
    }

    public mutating func move(
        to end: Int,
        tile: (Int) -> PhotoTile?,
        isSelected: (PhotoTile) -> Bool
    ) -> [Change] {
        let places = min(start, end) ... max(start, end)
        var entering: [PhotoTile] = []
        for place in places where covered[place] == nil {
            guard let tile = tile(place) else { continue }
            covered[place] = tile
            let before = wasSelected[Choice(tile)] ?? isSelected(tile)
            wasSelected[Choice(tile)] = before
            if before != selects {
                entering.append(tile)
            }
        }
        var leaving: [PhotoTile] = []
        for (place, tile) in covered where !places.contains(place) {
            covered[place] = nil
            if wasSelected[Choice(tile)] != selects {
                leaving.append(tile)
            }
        }
        return [Change(tiles: entering, selected: selects), Change(tiles: leaving, selected: !selects)]
            .filter { !$0.tiles.isEmpty }
    }
}
