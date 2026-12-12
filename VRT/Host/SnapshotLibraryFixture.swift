import SuwopShell
import UIKit

/// Builds the synthetic photo library used by previews and snapshot tests.
@MainActor enum SnapshotLibraryFixture {
    static func model(
        populated: Bool = true,
        cachedAlbums: Bool = false,
        selectedPhotoIDs: [Int64] = [],
        editClipboard: EditClipboard? = nil,
        pendingEditPastes: [PendingEditPaste] = []
    ) throws -> LibraryModel {
        let assets = populated ? assets() : []
        let album = StoredAlbum(
            key: AlbumKey(provider: .apple, scope: "vrt", albumID: "summer"),
            members: assets.map(\.key),
            permissions: AlbumPermissions(add: true, delete: true, remove: true, rename: true),
            title: "夏の思い出"
        )
        let root = FixtureCatalog.directory()
        let bridge = try CoreBridge(root: root)
        let catalog = try FixtureCatalog(root: root, appleScope: "vrt")
        if let editClipboard {
            try catalog.put(editClipboard, key: "edit.clipboard")
        }
        for paste in pendingEditPastes {
            guard let id = try String(data: Wire.encoder().encode(paste.key), encoding: .utf8)
            else { throw CancellationError() }
            try catalog.insert(paste, id: id, family: 9)
        }
        let requests = try bridge.call(
            0,
            input: .object(["type": .string("initialize"), "scope": .string("vrt")])
        ).decode([EffectRequest].self)
        guard requests.isEmpty else { throw CancellationError() }
        try refreshPhotos(bridge, assets: assets)
        if editClipboard == nil, populated {
            try refreshAlbums(bridge, albums: [album], cachedAlbums: cachedAlbums)
            if cachedAlbums {
                // Reopen photo access without renewing album membership.
                try refreshPhotos(bridge, assets: assets)
            }
        }
        if !selectedPhotoIDs.isEmpty {
            let effects = try bridge.call(0, input: .object([
                "type": .string("changeSelection"),
                "change": .object(["type": .string("select"), "ids": .from(selectedPhotoIDs), "selected": .bool(true)]),
            ])).decode([EffectRequest].self)
            guard effects.isEmpty else {
                throw SuwopError("Snapshot fixture selection produced unexpected effects")
            }
        }
        let view = try bridge.call(2).decode(ShellView.self)
        guard view.error == nil else {
            throw SuwopError("Snapshot fixture returned a library error")
        }
        let images = Dictionary(uniqueKeysWithValues: assets.enumerated().map { index, asset in
            (asset.key, image(index: index))
        })
        return LibraryModel(bridge: bridge, snapshotView: view, images: images)
    }

    private static func refreshPhotos(_ bridge: CoreBridge, assets: [StoredAsset]) throws {
        let refresh = try bridge.call(0, input: .object([
            "type": .string("refresh"), "permission": .bool(false), "now": .number(1_751_846_400),
        ])).decode([EffectRequest].self)
        let scan = try request(refresh, named: "appleScanOpen")
        let first = LibrarySnapshot(provider: .apple, scope: "vrt", assets: Array(assets.prefix(256)), access: .full)
        guard case var .object(fields) = try JSONValue.from(first) else { throw CancellationError() }
        var offset = first.assets.count
        if offset < assets.count {
            fields["scan"] = .string("vrt")
        }
        var effects = try resolve(bridge, request: scan, value: .object(fields))
        while offset < assets.count {
            let next = try request(effects, named: "appleScanNext")
            let batch = Array(assets.dropFirst(offset).prefix(256))
            offset += batch.count
            effects = try resolve(bridge, request: next, value: .object([
                "assets": .from(batch), "done": .bool(offset == assets.count),
            ]))
        }
        if !effects.isEmpty {
            let close = try request(effects, named: "appleScanClose")
            effects = try resolve(bridge, request: close, value: .null)
        }
        guard effects.isEmpty else { throw CancellationError() }
    }

    private static func refreshAlbums(_ bridge: CoreBridge, albums items: [StoredAlbum], cachedAlbums: Bool) throws {
        let albums = try bridge.call(0, input: .object(["type": .string("refreshAlbums")]))
            .decode([EffectRequest].self)
        let load = try request(albums, named: "appleAlbums")
        let list = AlbumSnapshot(access: .full, albums: items, provider: .apple, scope: "vrt")
        guard try resolve(bridge, request: load, value: .from(list)).isEmpty else { throw CancellationError() }
        if cachedAlbums {
            let changes = try bridge.call(0, input: .object(["type": .string("appleChanged")]))
                .decode([EffectRequest].self)
            guard changes.isEmpty else { throw CancellationError() }
        }
    }

    private static func request(_ effects: [EffectRequest], named expected: String) throws -> EffectRequest {
        guard let effect = effects.first, effect.effect["Io"]?.type == expected else {
            throw SuwopError("Snapshot fixture expected the \(expected) effect")
        }
        return effect
    }

    static func resolve(
        _ bridge: CoreBridge,
        request: EffectRequest,
        value: JSONValue
    ) throws -> [EffectRequest] {
        try bridge.call(1, input: .object([
            "id": .number(Double(request.id)),
            "response": .object(["value": value, "error": .null]),
        ])).decode([EffectRequest].self)
    }

    static func assets() -> [StoredAsset] {
        let roles: [ResourceRole] = [.image, .video, .rawImage, .image, .image, .image]
        return roles.enumerated().map { index, role in
            StoredAsset(
                appleVisibility: .visible,
                key: AssetKey(provider: .apple, scope: "vrt", assetID: "photo-\(index)"),
                name: index == 1 ? "海辺の動画.MOV" : "夏の写真-\(index).JPG",
                capturedAt: Date(timeIntervalSince1970: 1_751_328_000 + Double(index) * 86400),
                revision: "fixture-1",
                resources: [
                    PhotoResource(
                        id: "original-\(index)",
                        name: "original-\(index)",
                        role: role,
                        sha1: String(repeating: String(index), count: 40),
                        bytes: 2_500_000
                    ),
                ],
                isFavorite: index == 0,
                latitude: index == 0 ? 35.681 : nil,
                longitude: index == 0 ? 139.767 : nil
            )
        }
    }

    static func image(index: Int) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let colors: [UIColor] = [.systemTeal, .systemOrange, .systemIndigo, .systemGreen, .systemPink, .systemBlue]
        return UIGraphicsImageRenderer(size: CGSize(width: 360, height: 360), format: format).image { context in
            colors[index].setFill()
            context.fill(CGRect(x: 0, y: 0, width: 360, height: 360))
            UIColor.white.withAlphaComponent(0.8).setFill()
            context.cgContext.fillEllipse(in: CGRect(x: 200, y: 35, width: 90, height: 90))
            UIColor.black.withAlphaComponent(0.3).setFill()
            context.fill(CGRect(x: 0, y: 240, width: 360, height: 120))
        }
    }
}
