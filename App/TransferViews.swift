import SuwopShell
import SwiftUI

struct PhotoInfo: View {
    private let referenceKeys: Set<AssetKey>
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var pendingSource: Provider?
    @State private var pendingDestination: Provider?
    @State private var pendingKeys: [AssetKey] = []
    @State private var pendingConnection: GalleryDestinationKey?
    @State private var wantsMove = false
    @State private var pendingMetadata: MetadataTarget?
    init(photo: UnifiedPhoto, model: LibraryModel) {
        referenceKeys = Set(photo.assets.map(\.key))
        self.model = model
    }

    private var currentPhoto: UnifiedPhoto? {
        model.photos.first { !$0.assets.allSatisfy { !referenceKeys.contains($0.key) } }
    }

    private var photo: UnifiedPhoto {
        currentPhoto ?? UnifiedPhoto(assets: [], presence: .unverified)
    }

    var body: some View {
        NavigationStack {
            Group {
                if currentPhoto != nil {
                    details
                } else {
                    ContentUnavailableView(
                        "写真を表示できません",
                        systemImage: "photo",
                        description: Text("アクセスが変わりました。一覧を更新してください。")
                    )
                }
            }
            .onChange(of: model.thumbnailGeneration) {
                pendingMetadata = nil
                pendingSource = nil
            }

            .navigationTitle("写真の保存先")
            .sheet(item: $pendingMetadata) { PhotoMetadataEditor(target: $0, model: model) }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
            .confirmationDialog(
                wantsMove ? "移動の準備を開始しますか？" : "原本をコピーしますか？",
                isPresented: Binding(
                    get: { pendingSource != nil },
                    set: {
                        if !$0 {
                            pendingSource = nil
                        }
                    }
                ),
                titleVisibility: .visible
            ) {
                if let source = pendingSource {
                    Button(wantsMove ? "コピーして移動を準備" : "コピーを開始") {
                        if let pendingConnection {
                            model.copy(keys: pendingKeys, to: pendingConnection, move: wantsMove)
                        } else {
                            model.copy(photo, from: source, to: pendingDestination, move: wantsMove)
                        }
                        dismiss()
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
        provider: Provider,
        group: (key: GalleryDestinationKey, assets: [StoredAsset]),
        showsSource: Bool,
        blocked: Bool
    ) -> some View {
        let keys = group.assets.map(\.key)
        let prefix = showsSource ? "\(model.contextualConnectionTitle(group.key)) から " : ""
        let movable = provider != .amazon && model.isActiveConnection(group.key)
            && group.assets.allSatisfy(\.deletionBlockers.isEmpty)
        ForEach(model.copyDestinations.filter { $0.id != group.key }) { destination in
            let title = model.contextualConnectionTitle(destination.id)
            Button("\(prefix)\(title) にコピー") {
                beginTransfer(provider: provider, keys: keys, destination: destination.id, move: false)
            }.disabled(!model.canTransfer || blocked)
            if movable, destination.id.provider != .amazon, model.isActiveConnection(destination.id) {
                Button("\(prefix)\(title) へ移動") {
                    beginTransfer(provider: provider, keys: keys, destination: destination.id, move: true)
                }.disabled(!model.canTransfer || blocked)
            }
        }
        unconnectedTransferButtons(provider: provider, keys: keys, blocked: blocked)
    }

    private func unconnectedTransferButtons(provider: Provider, keys: [AssetKey], blocked: Bool) -> some View {
        ForEach(
            [Provider.immich, .amazon].filter { $0 != provider && !model.hasConnection($0) },
            id: \.self
        ) { destination in
            Button("\(destination.title) にコピー") {
                beginProviderTransfer(provider: provider, destination: destination, keys: keys, move: false)
            }.disabled(!model.canTransfer || blocked)
            if provider != .amazon, destination != .amazon {
                Button("\(destination.title) へ移動") {
                    beginProviderTransfer(provider: provider, destination: destination, keys: keys, move: true)
                }.disabled(!model.canTransfer || blocked)
            }
        }
    }

    private func beginProviderTransfer(provider: Provider, destination: Provider, keys: [AssetKey], move: Bool) {
        wantsMove = move
        pendingSource = provider
        pendingKeys = keys
        pendingConnection = nil
        pendingDestination = destination
    }

    private func beginTransfer(provider: Provider, keys: [AssetKey], destination: GalleryDestinationKey, move: Bool) {
        wantsMove = move
        pendingSource = provider
        pendingKeys = keys
        if destination.provider == .apple {
            pendingConnection = nil
            pendingDestination = .apple
        } else {
            pendingConnection = destination
            pendingDestination = nil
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
                                provider: provider,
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
            Section("転送について") {
                Text("コピーはすべての原本を対象にします。RAW＋JPEGは両方を検証します。編集履歴・アルバム・人物認識などのサービス固有情報は移しません。")
                Text("移動はコピー → 転送先の原本検証 → 確認画面 → 両方を再検証 → 元の削除の順です。検証失敗時は元データを削除しません。")
            }.font(.caption).foregroundStyle(.secondary)
        }
    }
}

struct TransfersView: View {
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var pending: TransferReceipt?
    var body: some View {
        NavigationStack {
            List {
                if !hasNoRecords {
                    Section {
                        Text("コピーが終わっても元は残します。移動の完了は下の確認ボタンから行ってください。中断した削除を自動再試行することはありません。")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                if !model.uploadIntents.isEmpty {
                    Section("結果を確認するアップロード") {
                        ForEach(Array(model.uploadIntents.enumerated()), id: \.offset) { _, upload in
                            UploadIntentRecoveryRow(model: model, upload: upload)
                        }
                    }
                }
                if !model.pendingUploads.isEmpty {
                    Section("未完了コピーの再開記録") {
                        ForEach(Array(model.pendingUploads.enumerated()), id: \.offset) { _, upload in
                            UploadRecoveryRow(model: model, upload: upload)
                        }
                    }
                }
                ForEach(model.receipts.sorted { $0.createdAt > $1.createdAt }) { receipt in
                    Section {
                        Text(receipt.source.first?.name ?? "写真").font(.headline)
                        Text(
                            "\(receipt.source.first?.key.provider.title ?? "転送元") → \(receipt.destinationProvider.title)"
                        )
                        Text(receipt.createdAt, style: .date).font(.caption).foregroundStyle(.secondary)
                        Text(phase(receipt.phase))
                        Text("転送元 \(receipt.source.count) アセット / 検証した原本 \(receipt.signatures.count) ファイル")
                            .font(.caption)
                        if receipt.phase == .copied {
                            let blockers = model.moveBlockers(receipt)
                            if blockers.isEmpty {
                                Button("元を削除して移動を完了", role: .destructive) { pending = receipt }
                            } else {
                                ForEach(blockers, id: \.self) { Text($0).font(.caption).foregroundStyle(.secondary) }
                            }
                        }
                        if receipt.phase == .deletingSource || receipt.phase == .deletionUncertain {
                            Text("削除結果の確認が必要です。両方のライブラリを更新し、最近削除した項目・ゴミ箱も確認してください。")
                                .font(.caption).foregroundStyle(.orange)
                        }
                        if receipt.phase == .copying {
                            Text("転送・検証が未完了です。元データは自動削除しません。両方を更新して、保存済みファイルを確認してください。同じコピー操作を選ぶと続行できるか確認します。")
                                .font(.caption).foregroundStyle(.orange)
                        }
                    }
                }
            }
            .overlay {
                if hasNoRecords {
                    ContentUnavailableView("転送履歴はまだありません", systemImage: "arrow.left.arrow.right")
                }
            }
            .navigationTitle("転送履歴・移動確認")
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
            .confirmationDialog(
                "元データを削除して移動を完了しますか？",
                isPresented: Binding(get: { pending != nil }, set: {
                    if !$0 {
                        pending = nil
                    }
                }),
                titleVisibility: .visible
            ) {
                if let receipt = pending {
                    Button("原本を再検証して移動を完了", role: .destructive) { model.completeMove(receipt) }
                }
            } message: {
                Text(
                    "Apple Photos の削除は、iCloud 写真が有効な他の端末にも同期されます。転送元のアルバム所属・編集履歴などは移行されません。元データは最近削除した項目／ゴミ箱に入り、永久削除は要求しません。"
                )
            }
        }
        #if os(macOS)
        .frame(minWidth: 560, minHeight: 600)
        #endif
    }

    private var hasNoRecords: Bool {
        model.receipts.isEmpty && model.pendingUploads.isEmpty && model.uploadIntents.isEmpty
    }

    private func phase(_ phase: TransferPhase) -> String {
        switch phase {
        case .copying: "転送・検証が未完了"
        case .copied: "コピー検証済み・元データ保持"
        case .deletingSource: "削除処理の結果を要確認"
        case .moved: "移動完了"
        case .deletionUncertain: "削除結果が未確定"
        }
    }
}

private struct UploadRecoveryRow: View {
    @ObservedObject var model: LibraryModel
    let upload: PendingUpload
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(upload.source.name).font(.headline)
            Text(upload.key.scope).font(.caption).foregroundStyle(.secondary)
            Text("コピー先を削除した場合や、続行をやめる場合に解除できます。写真と転送履歴は残します。")
                .font(.caption)
            Button("再開記録を解除", role: .destructive) { model.forgetUploadRecord(upload) }
                .disabled(model.isBusy)
        }
    }
}

private struct UploadIntentRecoveryRow: View {
    @ObservedObject var model: LibraryModel
    let upload: UploadIntent
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(upload.source.name).font(.headline)
            Text(upload.scope).font(.caption).foregroundStyle(.secondary)
            Text("同じコピー操作から保存済みの原本を照合します。結果が確認できない場合や、続行をやめる場合に開始記録を解除できます。写真と転送履歴は残します。")
                .font(.caption)
            Button("開始記録を解除", role: .destructive) { model.forgetUploadIntent(upload) }
                .disabled(model.isBusy)
        }
    }
}

func platformImage(_ image: PlatformImage) -> Image {
    #if os(iOS)
        return Image(uiImage: image)
    #else
        return Image(nsImage: image)
    #endif
}
