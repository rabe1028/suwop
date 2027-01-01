import SuwopShell
import SwiftUI

/// Only identifiers are kept. A photo that was hidden or protected since is not shown again.
struct RecentPhotos: Equatable {
    static let storageKey = "recentlyViewedPhotos"
    static let recordingKey = "recordsViewedPhotos"
    static let most = 50

    private(set) var keys: [AssetKey] = []

    /// One photo can be opened through any of its copies.
    mutating func add(_ viewed: ViewedPhoto) {
        let others = keys.filter { $0 != viewed.key && !viewed.copies.contains($0) }
        keys = Array(([viewed.key] + others).prefix(Self.most))
    }

    func tiles(_ query: LibraryQuery) async throws -> [PhotoTile] {
        guard !keys.isEmpty else { return [] }
        var known: Set<Int64> = []
        return try await query.assetTiles(.init(keys: keys)).map(\.tile).filter { known.insert($0.id).inserted }
    }
}

extension RecentPhotos: RawRepresentable {
    init?(rawValue: String) {
        guard let saved = try? JSONDecoder().decode([AssetKey].self, from: Data(rawValue.utf8)) else { return nil }
        keys = Array(saved.prefix(Self.most))
    }

    var rawValue: String {
        keys.settingText ?? "[]"
    }
}

struct ViewedPhoto: Equatable {
    let key: AssetKey
    let copies: Set<AssetKey>
}

extension ViewedPhoto {
    /// A photo is described only while the ordinary library shows it.
    @MainActor init?(_ photos: ViewerPhotos, in model: LibraryModel, isRecording: Bool) {
        guard isRecording, !photos.source.isReview,
              let shown = photos.shown, let photo = photos.photo(in: model) else { return nil }
        self.init(key: shown.preview.key, copies: Set(photo.assets.map(\.key)))
    }
}

extension View {
    func remembersViewed(_ photos: ViewerPhotos, in model: LibraryModel) -> some View {
        modifier(ViewedPhotoRecording(model: model, photos: photos))
    }
}

private struct ViewedPhotoRecording: ViewModifier {
    @ObservedObject var model: LibraryModel
    let photos: ViewerPhotos
    @AppStorage(RecentPhotos.storageKey) private var recent = RecentPhotos()
    @AppStorage(RecentPhotos.recordingKey) private var isOn = true
    @AppStorage(CollectionArrangement.storageKey) private var arrangement = CollectionArrangement()

    private var viewed: ViewedPhoto? {
        ViewedPhoto(photos, in: model, isRecording: isOn && arrangement.shown.contains(.recents))
    }

    func body(content: Content) -> some View {
        content.task(id: viewed) {
            guard let viewed else { return }
            // Photos that are only passed on the way to another one were not looked at.
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled {
                recent.add(viewed)
            }
        }
    }
}

struct RecentPhotosSection: View {
    private struct Reading: Equatable {
        let catalog: Int64
        let recent: RecentPhotos
    }

    @ObservedObject var model: LibraryModel
    let sceneID: String
    @AppStorage(RecentPhotos.storageKey) private var recent = RecentPhotos()
    @AppStorage(RecentPhotos.recordingKey) private var isOn = true
    @State private var tiles: [PhotoTile] = []
    @State private var viewer: ViewerRequest?
    @State private var clearing = false

    var body: some View {
        ScreenSection(title: CollectionSection.recents.title) {
            Menu {
                Toggle("表示した写真を記録", isOn: $isOn).accessibilityIdentifier("recordsViewedPhotos")
                Button("記録を消去", systemImage: "trash", role: .destructive) { clearing = true }
                    .disabled(recent.keys.isEmpty)
                    .accessibilityIdentifier("clearViewedPhotos")
            } label: {
                Image(systemName: "ellipsis.circle").font(.title3).sectionActionArea()
            }
            .accessibilityLabel("最近表示した項目の設定")
            .accessibilityIdentifier("viewedPhotosMenu")
        } content: {
            if tiles.isEmpty {
                Text(isOn ? "写真を開くと、ここに新しい順で並びます。記録はこの端末だけに残ります。" : "表示した写真の記録を止めています。")
                    .font(.subheadline).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                strip
            }
        }
        .task(id: Reading(catalog: model.catalogSeq, recent: recent)) {
            await model.reading { query in
                let read = try await recent.tiles(query)
                try Task.checkCancellation()
                tiles = read
            }
        }
        .photoViewer($viewer, model: model, sceneID: sceneID)
        .confirmationDialog("最近表示した項目の記録を消去しますか？", isPresented: $clearing, titleVisibility: .visible) {
            Button("記録を消去", role: .destructive) { recent = RecentPhotos() }
        } message: {
            Text("写真は削除されません。")
        }
    }

    private var strip: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 4) {
                ForEach(tiles, id: \.id) { tile in
                    PhotoTileButton(
                        model: model,
                        tile: tile,
                        framing: .square,
                        selected: false,
                        selecting: false,
                        related: true
                    ) { viewer = ViewerRequest($0, source: .listed(tiles)) }
                        .frame(width: 100, height: 100)
                }
            }
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
    }
}
