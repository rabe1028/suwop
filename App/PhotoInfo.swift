import SuwopShell
import SwiftUI

private extension TransferTarget {
    var presentationID: GalleryDestinationKey {
        connection ?? GalleryDestinationKey(provider: provider, scope: "")
    }
}

struct PhotoInfo: View {
    private struct PendingTransfer {
        let keys: [AssetKey]
        let target: TransferTarget
        let intent: TransferIntent
    }

    private let referenceKeys: Set<AssetKey>
    private let isLeaving: Bool
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    private let showHistory: () -> Void
    @State private var pendingTransfer: PendingTransfer?
    @State private var pendingMetadata: MetadataTarget?
    init(
        photo: UnifiedPhoto, model: LibraryModel, isLeaving: Bool = false, showHistory: @escaping () -> Void = {}
    ) {
        self.showHistory = showHistory
        self.isLeaving = isLeaving
        referenceKeys = Set(photo.assets.map(\.key))
        self.model = model
    }

    private var currentPhoto: UnifiedPhoto? {
        isLeaving ? nil : model.details.first { $0.shares(referenceKeys) }?.photo
    }

    private var photo: UnifiedPhoto {
        currentPhoto ?? UnifiedPhoto(assets: [], presence: .unverified)
    }

    var body: some View {
        information.libraryErrorAlert(model)
    }

    private var information: some View {
        NavigationStack {
            Group {
                if currentPhoto != nil {
                    details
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
                pendingTransfer = nil
            }

            .navigationTitle("写真の保存先")
            .sheet(item: $pendingMetadata) { PhotoMetadataEditor(target: $0, model: model) }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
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
            } message: { Text("原本のダウンロード・アップロード・検証に通信量と一時空き容量が必要です。この段階では元データを削除しません。") }
        }
        #if os(macOS)
        .frame(minWidth: 580, minHeight: 640)
        #endif
    }

    private func sourceGroups(_ assets: [StoredAsset]) -> [(key: GalleryDestinationKey, assets: [StoredAsset])] {
        Dictionary(grouping: assets) { GalleryDestinationKey(provider: $0.key.provider, scope: $0.key.scope) }
            .map { (key: $0.key, assets: $0.value) }
            .sorted { $0.key.scope < $1.key.scope }
    }

    @ViewBuilder
    private func transferButtons(
        group: (key: GalleryDestinationKey, assets: [StoredAsset]),
        showsSource: Bool,
        blocked: Bool
    ) -> some View {
        let keys = group.assets.map(\.key)
        let movable = model.info(photo)?.moveSources.contains(group.key) == true
        let sourcePrefix = showsSource ? "\(model.contextualConnectionTitle(group.key)) から " : ""
        let targets = model.transferTargets.filter {
            $0.connection.map { $0 != group.key } ?? ($0.provider != group.key.provider)
        }
        ForEach(targets, id: \.presentationID) { target in
            let prefix = target.connection == nil ? "" : sourcePrefix
            let title = target.connection.map(model.contextualConnectionTitle) ?? target.provider.title
            Button("\(prefix)\(title) にコピー") {
                pendingTransfer = PendingTransfer(keys: keys, target: target, intent: .copy)
            }.disabled(!model.canTransfer || blocked)
            if movable, target.acceptsMove {
                Button("\(prefix)\(title) へ移動") {
                    pendingTransfer = PendingTransfer(keys: keys, target: target, intent: .move)
                }.disabled(!model.canTransfer || blocked)
            }
        }
    }

    private var details: some View {
        List {
            Section {
                Text(photo.presence.title)
                if let format = photo.rawFormatTitle {
                    Text(format)
                }
                if photo.hasImmichStack {
                    Text("Immich スタック（閲覧可能な原本のみ）")
                }
            }
            ForEach(Provider.allCases, id: \.self) { provider in
                let assets = photo.assets.filter { $0.key.provider == provider }
                let canOperate = assets.allSatisfy { model.operationKeys(photo).contains($0.key) }
                Section(provider.title) {
                    if assets.isEmpty {
                        Text("未検出（未照合の原本がある場合は未確定）").foregroundStyle(.secondary)
                    }
                    ForEach(assets) { asset in
                        VStack(alignment: .leading, spacing: 7) {
                            Text(asset.name).font(.subheadline.bold())
                            if let date = asset.capturedAt {
                                Text(date.formatted(date: .abbreviated, time: .shortened)).font(.caption)
                            } else {
                                Text("撮影日時不明").font(.caption).foregroundStyle(.secondary)
                            }
                            if let latitude = asset.latitude, let longitude = asset.longitude {
                                Text("位置: \(latitude), \(longitude)").font(.caption).textSelection(.enabled)
                            }
                            ForEach(asset.resources) { resource in
                                VStack(alignment: .leading, spacing: 2) {
                                    HStack {
                                        Text(resource.formatTitle)
                                        Text(resource.name).lineLimit(1)
                                        Spacer()
                                        if let bytes = resource.bytes {
                                            Text(ByteCountFormatter.string(
                                                fromByteCount: bytes,
                                                countStyle: .file
                                            ))
                                        }
                                    }.font(.caption)
                                    Text(resource.sha1.map { "SHA-1: \($0)" } ?? "原本未照合")
                                        .font(.caption2.monospaced()).foregroundStyle(.secondary)
                                        .textSelection(.enabled)
                                }
                            }
                            ForEach(asset.deletionBlockers, id: \.self) {
                                Text($0).font(.caption).foregroundStyle(.orange)
                            }
                        }.padding(.vertical, 4)
                    }
                    if !assets.isEmpty {
                        ForEach(model.metadataTargets(photo).filter { $0.provider == provider }) { target in
                            Button("日時・位置情報を変更") { pendingMetadata = target }
                                .disabled(model.isBusy || !canOperate)
                        }
                        ForEach(sourceGroups(assets), id: \.key) { group in
                            transferButtons(
                                group: group,
                                showsSource: sourceGroups(assets).count > 1,
                                blocked: !canOperate
                            )
                        }
                        if provider == .apple {
                            Button(
                                assets.count > 1 ? "Apple 側のすべての \(assets.count) 件を削除" : "Apple Photos から削除",
                                role: .destructive
                            ) { model.trashOnApple([photo]) }
                                .disabled(model.isBusy || !canOperate)
                        }
                        if provider == .immich {
                            Button("Immich のゴミ箱に移す", role: .destructive) { model.trashOnImmich([photo]) }
                                .disabled(model.isBusy || !canOperate)
                        }
                    }
                }
            }
            if photo.presence == .both {
                Section {
                    Button("両方から削除（原本一致のみ）", role: .destructive) { model.trashBoth(photo) }
                        .disabled(model.isBusy || !photo.assets
                            .allSatisfy { model.operationKeys(photo).contains($0.key) })
                        .accessibilityIdentifier("trashBoth")
                } footer: {
                    Text("先に Immich のゴミ箱へ移し、次に Apple Photos 側の削除を確認します。途中で止めると Immich 側だけがゴミ箱に残ります。")
                }
            }
            Section("転送について") {
                Text("コピーはすべての原本を対象にします。RAW＋JPEGは両方を検証します。編集履歴・アルバム・人物認識などのサービス固有情報は移しません。")
                Text("移動はコピー → 転送先の原本検証 → 確認画面 → 両方を再検証 → 元の削除の順です。検証失敗時は元データを削除しません。")
            }.font(.caption).foregroundStyle(.secondary)
        }
    }
}
