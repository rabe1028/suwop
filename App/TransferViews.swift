import SuwopShell
import SwiftUI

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
