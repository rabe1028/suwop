import Foundation

/// Prepared off MainActor from one immutable view. These are presentation lookup
/// tables, never authority for reading or modifying a photo.
public struct LibraryPresentationIndex: Sendable {
    public struct Row: Identifiable, Sendable {
        public let id: String
        public let photo: UnifiedPhoto
    }

    public let photoIDs: [String]
    public let visibleRows: [Row]
    public let visiblePhotos: [UnifiedPhoto]
    public let visiblePositions: [String: Int]
    public let assetKeys: Set<AssetKey>
    public let selectedPhotoIDs: Set<String>
    public let operationKeys: Set<AssetKey>
    public let organizationRevisions: [AssetKey: String]
    private let catalogPhotos: [UnifiedPhoto]
    private let catalogPositions: [AssetKey: Int]
    private let albumPages: [AlbumKey: (photos: [UnifiedPhoto], positions: [String: Int])]

    public init(view: ViewModel) {
        let rows = view.photos.map { Row(id: $0.id, photo: $0) }
        photoIDs = rows.map(\.id)
        let byID = Dictionary(rows.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        visibleRows = view.browser.photoIDs.compactMap { byID[$0] }
        visiblePhotos = visibleRows.map(\.photo)
        visiblePositions = Self.positions(in: visibleRows)
        catalogPhotos = view.photos
        var positions: [AssetKey: Int] = [:]
        for (position, photo) in view.photos.enumerated() {
            for asset in photo.assets where positions[asset.key] == nil {
                positions[asset.key] = position
            }
        }
        catalogPositions = positions
        assetKeys = Set(positions.keys)
        var albums: [AlbumKey: (photos: [UnifiedPhoto], positions: [String: Int])] = [:]
        for album in view.albums where albums[album.album.key] == nil {
            let members = album.photoIDs.compactMap { byID[$0] }
            albums[album.album.key] = (members.map(\.photo), Self.positions(in: members))
        }
        albumPages = albums
        selectedPhotoIDs = Set(view.gallerySelection.photoIDs)
        operationKeys = Set(view.ordinaryContentKeys)
        organizationRevisions = view.organization.referenceDate == nil ? [:] : Self.organizationRevisions(
            authorizedKeys: operationKeys, snapshots: view.state.snapshots
        )
    }

    private static func positions(in rows: [Row]) -> [String: Int] {
        Dictionary(rows.enumerated().map { ($1.id, $0) }, uniquingKeysWith: { first, _ in first })
    }

    func catalogPosition(for key: AssetKey) -> Int? {
        catalogPositions[key]
    }

    func catalogPhoto(at position: Int) -> UnifiedPhoto {
        catalogPhotos[position]
    }

    public func viewerPages(
        showing photo: UnifiedPhoto?,
        in album: AlbumKey?,
        organizationReview: Bool
    ) -> PhotoViewerPages {
        if organizationReview {
            return PhotoViewerPages(photos: [], appended: photo, position: 0)
        }
        let order = album.map { albumPages[$0] ?? (photos: [], positions: [:]) }
        let photos = order?.photos ?? visiblePhotos
        let positions = order?.positions ?? visiblePositions
        guard let photo else { return PhotoViewerPages(photos: photos, position: 0) }
        if let position = positions[photo.id] {
            return PhotoViewerPages(photos: photos, position: position)
        }
        return PhotoViewerPages(photos: photos, appended: photo, position: photos.count)
    }

    /// Display-only freshness index; Rust remains the source of grouping and authority.
    public static func organizationRevisions(
        authorizedKeys: Set<AssetKey>, snapshots: [LibrarySnapshot]
    ) -> [AssetKey: String] {
        var revisions: [AssetKey: String] = [:]
        var ambiguous: Set<AssetKey> = []
        for snapshot in snapshots {
            for asset in snapshot.assets where authorizedKeys.contains(asset.key) {
                if revisions.updateValue(asset.revision, forKey: asset.key) != nil {
                    ambiguous.insert(asset.key)
                }
            }
        }
        for key in ambiguous {
            revisions.removeValue(forKey: key)
        }
        return revisions
    }
}
