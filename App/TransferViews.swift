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
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    private let showHistory: () -> Void
    @State private var pendingTransfer: PendingTransfer?
    @State private var pendingMetadata: MetadataTarget?
    init(photo: UnifiedPhoto, model: LibraryModel, showHistory: @escaping () -> Void = {}) {
        self.showHistory = showHistory
        referenceKeys = Set(photo.assets.map(\.key))
        self.model = model
    }

    private var currentPhoto: UnifiedPhoto? {
        guard let detail = model.detail, !referenceKeys.isDisjoint(with: detail.members.map(\.key)) else { return nil }
        return UnifiedPhoto(assets: detail.members, presence: detail.presence)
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

struct TransfersView: View {
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var pending: TransferReceipt?
    var body: some View {
        NavigationStack {
            List {
                if model.isBusy {
                    HStack {
                        ProgressView().controlSize(.small)
                        LibraryProgressText(progress: model.progress, fallback: model.view?.status ?? "処理中…")
                    }
                }
                if !hasNoRecords {
                    Section {
                        Text("コピーが終わっても元は残します。移動の完了は下の確認ボタンから行ってください。中断した削除を自動再試行することはありません。")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                HistoryNavigation(model: model, family: .uploadIntent)
                HistoryNavigation(model: model, family: .pendingUpload)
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
                if model.receipts.count == 50, let last = model.receipts.last {
                    Button("次の転送記録") { Task { await readReceipts(.init(createdAt: last.createdAt, id: last.id)) } }
                }
                ForEach(model.receipts, id: \.id) { receipt in
                    Section {
                        Text(receipt.names.first ?? "写真").font(.headline)
                        Text(receipt.createdAt, style: .date).font(.caption).foregroundStyle(.secondary)
                        Text(phase(receipt.phase))
                        Text("転送元 \(receipt.sources) アセット / 転送先 \(receipt.destinations) アセット")
                            .font(.caption)
                        if receipt.phase == .copied {
                            let blockers = receipt.moveBlockers
                            if blockers.isEmpty, model.isBusy {
                                Text("処理中です。システムの確認画面が表示された場合は内容を確認してください。")
                                    .font(.caption)
                            } else if blockers.isEmpty {
                                Button("元を削除して移動を完了", role: .destructive) { Task {
                                    do {
                                        let result = try await model.query?.receiptDetail(.init(id: receipt.id))
                                        if model.canConfirmMove, result?.moveBlockers.isEmpty == true {
                                            pending = result?.receipt
                                        }
                                    } catch { model.errorMessage = error.userFacingMessage }
                                } }.disabled(!model.canConfirmMove)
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
                if hasNoRecords, !model.isBusy {
                    ContentUnavailableView("転送履歴はまだありません", systemImage: "arrow.left.arrow.right")
                }
            }
            .task(id: model.catalogSeq) {
                await model.readHistory(.uploadIntent)
                await model.readHistory(.pendingUpload)
            }
            .task(id: model.catalogSeq) { await readReceipts(nil) }
            .libraryErrorAlert(model)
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
                        .disabled(!model.canConfirmMove)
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

    private func readReceipts(_ after: ReceiptCursor?) async {
        do {
            let page = try await model.query?.receipts(.init(after: after, limit: 50))
            try Task.checkCancellation()
            model.receipts = page ?? []
        } catch {
            if !Task.isCancelled {
                model.errorMessage = error.userFacingMessage
            }
        }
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
