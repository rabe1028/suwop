import SuwopShell
import SwiftUI

enum PhotoInfoPage: Hashable {
    case album(AlbumKey)
    case nearby(PhotoPoint)
}

struct PhotoInfo: View {
    private let referenceKeys: Set<AssetKey>
    private let isLeaving: Bool
    @ObservedObject var model: LibraryModel
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.dismiss) private var dismiss
    private let showHistory: () -> Void
    @State private var pendingTransfer: TransferChoice?
    @State private var pendingMetadata: MetadataTarget?
    @State private var pendingKeywords: MetadataTarget?
    @State private var albums = PhotoAlbumList()
    @State private var path: [PhotoInfoPage] = []
    @State private var sceneID = UUID().uuidString
    #if os(iOS)
        @State private var detent = PresentationDetent.medium
    #endif

    init(
        photo: UnifiedPhoto, model: LibraryModel, isLeaving: Bool = false, showHistory: @escaping () -> Void = {}
    ) {
        self.showHistory = showHistory
        self.isLeaving = isLeaving
        referenceKeys = Set(photo.assets.map(\.key))
        self.model = model
    }

    private var detail: SuwopShell.PhotoInfo? {
        isLeaving ? nil : model.details.first { $0.shares(referenceKeys) }
    }

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if let detail {
                    sections(detail)
                } else if !isLeaving {
                    ContentUnavailableView(
                        "写真を表示できません",
                        systemImage: "photo",
                        description: Text("アクセスが変わりました。一覧を更新してください。")
                    )
                }
            }
            .onChange(of: model.thumbnailGeneration) {
                pendingMetadata = nil
                pendingKeywords = nil
                pendingTransfer = nil
            }
            .navigationTitle("情報").inlineTitle()
            .navigationDestination(for: PhotoInfoPage.self) { page in
                switch page {
                case let .album(key): AlbumDetailView(model: model, key: key)
                case let .nearby(point):
                    NearbyPhotosScreen(
                        model: model, latitude: point.latitude, longitude: point.longitude, sceneID: sceneID
                    )
                }
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
            .sheet(item: $pendingMetadata) {
                PhotoMetadataEditor(target: $0, model: model)
                    .preferredColorScheme(colorScheme)
                    .showsLibraryErrors(of: model)
            }
            .sheet(item: $pendingKeywords) {
                PhotoLabelEditor(target: $0, model: model)
                    .preferredColorScheme(colorScheme)
                    .showsLibraryErrors(of: model)
            }
            .confirmationDialog(
                pendingTransfer?.intent == .move ? "移動の準備を開始しますか？" : "原本をコピーしますか？",
                isPresented: Binding(
                    get: { pendingTransfer != nil },
                    set: {
                        if !$0 {
                            pendingTransfer = nil
                        }
                    }
                ),
                titleVisibility: .visible
            ) {
                if let pendingTransfer {
                    Button(pendingTransfer.intent == .move ? "コピーして移動を準備" : "コピーを開始") {
                        model.transfer(
                            keys: pendingTransfer.keys,
                            to: pendingTransfer.target,
                            intent: pendingTransfer.intent
                        )
                        showHistory()
                    }
                }
            } message: {
                Text("""
                \(pendingTransfer?.title ?? "")します。\
                原本のダウンロード・アップロード・検証に通信量と一時空き容量が必要です。この段階では元データを削除しません。
                """)
            }
        }
        .libraryErrorAlert(model)
        #if os(macOS)
            .frame(minWidth: 580, minHeight: 640)
        #else
            .presentationDetents([.medium, .large], selection: $detent)
            .onChange(of: path.isEmpty) { _, isEmpty in
                if !isEmpty {
                    detent = .large
                }
            }
            .presentationBackground(.thickMaterial)
        #endif
    }

    private func sections(_ detail: SuwopShell.PhotoInfo) -> some View {
        let photo = detail.photo
        let shown = model.shownAsset(of: photo)
        return List {
            PhotoFacts(detail: detail, shown: shown, model: model) { pendingMetadata = $0 }
            PhotoLabelSections(detail: detail, model: model) { pendingKeywords = $0 }
            if !model.isReadOnlyPresentation(photo) {
                PhotoDetailSection(detail: detail)
            }
            if let shown, let point = PhotoPoint(shown) {
                PhotoPlaceSection(point: point, showsMap: model.isOrdinary(shown, in: detail))
            }
            PhotoAlbumSection(list: albums)
            PhotoStorage(photo: photo, model: model)
            PhotoTransfers(photo: photo, model: model) { pendingTransfer = $0 }
            PhotoDeletion(photo: photo, model: model)
        }
        .task(id: albumRequest(detail)) {
            let keys = albumRequest(detail).keys
            await model.reading { query in
                try await albums.read(keys) { try await query.albums(.init(key: $0, limit: 1)).first }
            }
        }
    }

    private func albumRequest(_ detail: SuwopShell.PhotoInfo) -> PhotoAlbumList.Request {
        .init(
            keys: model.isReadOnlyPresentation(detail.photo) ? [] : detail.albums,
            limit: albums.limit,
            catalog: model.catalogSeq
        )
    }
}
