import SuwopShell
import SwiftUI
import UIKit

/// The real gallery over several years of drawn photos. No photo library or network service is opened.
@MainActor struct InteractiveLibraryHost: View {
    @State private var model: LibraryModel?
    @State private var failure: String?

    var body: some View {
        Group {
            if let model {
                GalleryView(model: model).fixedPlaces()
            } else if let failure {
                Text(failure)
            } else {
                ProgressView()
            }
        }
        .environment(\.dynamicTypeSize, VRTLaunch.arguments.contains("--large-text") ? .accessibility3 : .large)
        .task {
            guard model == nil else { return }
            do {
                model = try await SyntheticLibrary(count: VRTLaunch.value(after: "--library-size").flatMap(Int.init))
                    .start()
            } catch { failure = error.userFacingMessage }
        }
    }
}

@MainActor private final class SyntheticLibrary {
    private static let scope = "synthetic-library"
    private static let page = 256
    private static let newest = Date(timeIntervalSince1970: 1_798_300_800)
    private var assets: [StoredAsset]
    private var albums: [StoredAlbum]

    init(count: Int?) {
        assets = (0 ..< (count ?? 600)).map(Self.asset)
        albums = Self.albums(of: assets)
        if VRTLaunch.arguments.contains("--places") {
            for (index, latitude) in [35.681, 35.682, 34.702, 35.683].enumerated() {
                assets[index].latitude = latitude
                assets[index].longitude = latitude > 35 ? 139.767 : 135.495
            }
        }
    }

    func start() async throws -> LibraryModel {
        let root = FixtureCatalog.directory()
        let store = try LocalStore(root: root)
        let configured = try await store.configureInference(dimensions: 256, budget: 1536 << 20)
        try await store.pauseInference(key: configured.modelKey)
        let search = SyntheticContent.search(in: store)
        await search.restore()
        let model = try LibraryModel(
            runtime: RustRuntime(root: root),
            semanticSearch: search,
            thumbnailEffect: { key, preview in SyntheticPhoto(key).image(preview: preview) },
            executeEffect: { operation in try self.execute(operation) }
        )
        model.configureImageCaches()
        model.send(["type": .string("initialize"), "scope": .string(Self.scope)])
        await model.untilSettled()
        model.refresh()
        await model.untilSettled()
        search.library = model
        if VRTLaunch.arguments.contains("--analyzed-content") {
            try await SyntheticContent.index(store)
            await search.restore()
        }
        return model
    }

    private func execute(_ operation: ShellOperation) throws -> JSONValue {
        switch operation.type {
        case "appleScanOpen":
            offset = min(Self.page, assets.count)
            guard case var .object(fields) = try JSONValue.from(LibrarySnapshot(
                provider: .apple, scope: Self.scope, assets: Array(assets.prefix(offset)), access: .full
            )) else { throw CancellationError() }
            if offset < assets.count {
                fields["scan"] = .string(Self.scope)
            }
            return .object(fields)
        case "appleScanNext":
            let batch = Array(assets.dropFirst(offset).prefix(Self.page))
            offset += batch.count
            return try .object(["assets": .from(batch), "done": .bool(offset == assets.count)])
        case "appleScanClose": return .null
        case "appleAlbums":
            return try .from(AlbumSnapshot(access: .full, albums: albums, provider: .apple, scope: Self.scope))
        case "appleAlbumCreate": return try createAlbum(operation.data ?? .null)
        case "appleAlbumEdit": return try editAlbum(operation.data ?? .null)
        case "appleFavorite": return try favorite(operation.data ?? .null)
        default: throw SuwopError("Unexpected library fixture effect: \(operation.type)")
        }
    }

    private var offset = 0

    private static func albums(of assets: [StoredAsset]) -> [StoredAlbum] {
        ["京都旅行", "夏の思い出", "家族", "料理", "山歩き"].enumerated().map { index, title in
            album(
                index,
                title: title,
                members: assets.enumerated()
                    .filter { $0.offset % 5 == index }.prefix(40).map(\.element.key)
            )
        }
    }

    private static func album(_ number: Int, title: String, members: [AssetKey] = []) -> StoredAlbum {
        StoredAlbum(
            key: AlbumKey(provider: .apple, scope: scope, albumID: "album-\(number)"),
            members: members,
            permissions: AlbumPermissions(add: true, delete: true, remove: true, rename: true),
            title: title
        )
    }

    private func createAlbum(_ data: JSONValue) throws -> JSONValue {
        let title = try data["title"].decode(String.self)
        guard title != "作成できないアルバム" else { throw SuwopError("アルバムを作成できませんでした。") }
        let album = Self.album(albums.count, title: title)
        albums.append(album)
        return try .from(album)
    }

    private func editAlbum(_ data: JSONValue) throws -> JSONValue {
        let key = try data["key"].decode(AlbumKey.self)
        let edit = try data["edit"].decode(AlbumEdit.self)
        guard let index = albums.firstIndex(where: { $0.key == key }) else { throw SuwopError("Missing album") }
        switch edit.action {
        case .add: albums[index].members += edit.keys
        case .remove: albums[index].members.removeAll { edit.keys.contains($0) }
        case .rename: albums[index].title = edit.title ?? albums[index].title
        case .delete: albums.remove(at: index)
        }
        return .null
    }

    private func favorite(_ data: JSONValue) throws -> JSONValue {
        let keys = try Set(data["expected"].decode([AppleFavoriteWitness].self).map(\.key.assetID))
        guard !keys.contains("photo-2") else { throw SuwopError("お気に入りを変更できませんでした。") }
        let value = try data["value"].decode(Bool.self)
        var changed: [StoredAsset] = []
        for index in assets.indices where keys.contains(assets[index].key.assetID) {
            assets[index].isFavorite = value
            changed.append(assets[index])
        }
        return try .from(changed)
    }

    private static func asset(_ index: Int) -> StoredAsset {
        let video = index % 11 == 4
        let name = video ? "IMG_\(4000 - index).MOV" : "IMG_\(4000 - index).HEIC"
        return StoredAsset(
            appleVisibility: .visible,
            key: AssetKey(provider: .apple, scope: scope, assetID: "photo-\(index)"),
            name: name,
            capturedAt: newest.addingTimeInterval(-Double(index / 6) * 86400 * 5.5 - Double(index % 6) * 1700),
            revision: "1",
            resources: [
                PhotoResource(
                    id: "original-\(index)",
                    name: name,
                    role: video ? .video : .image,
                    sha1: String(format: "%040x", index),
                    bytes: 2_500_000
                ),
            ],
            isFavorite: index % 13 == 0
        )
    }
}

private struct SyntheticPhoto {
    private let number: Int

    init(_ key: AssetKey) {
        number = Int(key.assetID.dropFirst("photo-".count)) ?? 0
    }

    func image(preview: Bool) -> UIImage {
        let long: CGFloat = preview ? 1600 : 360
        let ratio: CGFloat = [0.75, 1.333, 1, 0.5625, 1.777][number % 5]
        let size = ratio > 1
            ? CGSize(width: long, height: long / ratio)
            : CGSize(width: long * ratio, height: long)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: size, format: format).image { draw(in: $0.cgContext, size: size) }
    }

    private func draw(in context: CGContext, size: CGSize) {
        let hue = CGFloat(number * 47 % 360) / 360
        let colors = [
            UIColor(hue: hue, saturation: 0.45, brightness: 0.95, alpha: 1).cgColor,
            UIColor(hue: (hue + 0.12).truncatingRemainder(dividingBy: 1), saturation: 0.3, brightness: 1, alpha: 1)
                .cgColor,
        ] as CFArray
        if let sky = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1]) {
            context.drawLinearGradient(sky, start: .zero, end: CGPoint(x: 0, y: size.height), options: [])
        }
        UIColor.white.withAlphaComponent(0.85).setFill()
        let sun = min(size.width, size.height) * 0.16
        context.fillEllipse(in: CGRect(
            x: size.width * CGFloat(2 + number % 6) / 10, y: size.height * 0.2, width: sun, height: sun
        ))
        for layer in 0 ..< 3 {
            ridge(layer, hue: hue, in: context, size: size)
        }
    }

    private func ridge(_ layer: Int, hue: CGFloat, in context: CGContext, size: CGSize) {
        let base = size.height * (0.55 + CGFloat(layer) * 0.14)
        let height = size.height * 0.12
        context.beginPath()
        context.move(to: CGPoint(x: 0, y: size.height))
        for step in 0 ... 24 {
            let phase = CGFloat(step) / 24 * .pi * CGFloat(2 + (number + layer) % 3) + CGFloat(number + layer * 2)
            context.addLine(to: CGPoint(x: size.width * CGFloat(step) / 24, y: base + sin(phase) * height))
        }
        context.addLine(to: CGPoint(x: size.width, y: size.height))
        context.closePath()
        UIColor(
            hue: (hue + 0.3).truncatingRemainder(dividingBy: 1),
            saturation: 0.35 + CGFloat(layer) * 0.12,
            brightness: 0.62 - CGFloat(layer) * 0.16,
            alpha: 1
        ).setFill()
        context.fillPath()
    }
}
