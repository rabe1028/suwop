import Foundation

public extension Provider {
    var title: String {
        switch self {
        case .apple: "Apple Photos"
        case .immich: "Immich"
        case .amazon: "Amazon Photos"
        }
    }
}

public extension ResourceRole {
    var isOriginal: Bool {
        self != .auxiliary
    }

    var title: String {
        switch self {
        case .image: "写真"
        case .rawImage: "RAW"
        case .video: "動画"
        case .liveVideo: "Live Photo 動画"
        case .auxiliary: "編集・補助データ"
        }
    }
}

extension GalleryDestinationKey: Hashable {
    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.provider == rhs.provider && lhs.scope == rhs.scope
    }

    public func hash(into hasher: inout Hasher) {
        hasher.combine(provider)
        hasher.combine(scope)
    }
}

extension AssetKey: Hashable {
    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.provider == rhs.provider && lhs.scope == rhs.scope && lhs.assetID == rhs.assetID
    }

    public func hash(into hasher: inout Hasher) {
        hasher.combine(provider)
        hasher.combine(scope)
        hasher.combine(assetID)
    }
}

public extension AssetKey { var id: String {
    "\(provider.rawValue)|\(scope)|\(assetID)"
} }
extension StoredAsset: Identifiable { public var id: String {
    key.id
} }
extension AssetKey: Identifiable {}
extension PhotoTile: Identifiable {}
extension PhotoResource: Identifiable {}
extension TransferReceipt: Identifiable {}
extension MetadataTarget: Identifiable {}
public extension UnifiedPhoto {
    var isFavorite: Bool {
        assets.contains(where: \.isFavorite)
    }

    var name: String {
        assets.first?.name ?? "写真"
    }

    var resources: [PhotoResource] {
        assets.flatMap(\.resources)
    }

    var providers: Set<Provider> {
        Set(assets.map(\.key.provider))
    }
}

public extension PhotoFilter {
    var title: String {
        switch self {
        case .all: "すべて"
        case .favorites: "お気に入り"
        case .photos: "写真"
        case .videos: "ビデオ"
        case .live: "Live Photos"
        case .raw: "RAW"
        }
    }

    var symbol: String {
        switch self {
        case .all: "photo.on.rectangle"
        case .favorites: "heart.fill"
        case .photos: "photo"
        case .videos: "video.fill"
        case .live: "livephoto"
        case .raw: "camera.aperture"
        }
    }
}

public extension PhotoSort {
    static let offered: [Self] = [.newest, .oldest, .addedNewest, .addedOldest, .name]

    var title: String {
        switch self {
        case .newest: "新しい順"
        case .oldest: "古い順"
        case .name: "名前順"
        case .addedNewest: "追加日が新しい順"
        case .addedOldest: "追加日が古い順"
        }
    }

    var ordersByAddition: Bool {
        self == .addedNewest || self == .addedOldest
    }

    /// Names the photos without the date that this order goes by.
    var unknownDate: String {
        ordersByAddition ? "追加日不明" : "撮影日不明"
    }
}

public extension PhotoTile {
    var spokenTitle: String {
        spokenTitle(orderedBy: .newest)
    }

    func spokenTitle(orderedBy sort: PhotoSort) -> String {
        let kind = switch playback {
        case .video: "ビデオ"
        case .live: "Live Photo"
        case nil: badges & 8 != 0 ? "RAW 写真" : "写真"
        }
        let date = cursor.instant.map {
            (sort.ordersByAddition ? "追加日 " : "")
                + Date(timeIntervalSince1970: $0).formatted(date: .long, time: .shortened)
        }
        return [kind, date, badges & 1 != 0 ? "お気に入り" : nil, presence.title].compactMap(\.self).joined(separator: "、")
    }
}

extension UnifiedPhoto: Identifiable { public var id: String {
    assets.map(\.id).sorted().joined(separator: "+")
} }
public extension Presence {
    var title: String {
        switch self {
        case .amazon: "Amazon（他は未照合）"
        case .multiple: "複数の保存先に原本あり"
        case .both: "Apple・Immichに原本あり"
        case .appleOnly: "Apple のみ"
        case .immichOnly: "Immich のみ"
        case .partial: "一部だけ両方"
        case .unverified: "未照合"
        }
    }
}
