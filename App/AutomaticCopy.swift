import SuwopShell
import SwiftUI

extension LibraryModel {
    /// Scenes share the foreground work lane. Every tick returns to Rust for
    /// account selection, eligibility, durable admission and verification.
    func copyWhileVisible() async {
        while !Task.isCancelled {
            do {
                try await Task.sleep(for: .seconds(8))
                #if os(macOS)
                    await OriginalCopyLaunch.run(self)
                #endif
                try Task.checkCancellation()
                guard canStartWork, !isBusy, errorMessage == nil, let rules = libraryInfo?.autoCopies else { continue }
                guard let rule = rules.first(where: \.advance) else {
                    if copiesNeedRefresh {
                        copiesNeedRefresh = false
                        refresh(preservingError: true)
                    }
                    continue
                }
                let info = ProcessInfo.processInfo
                guard !info.isLowPowerModeEnabled,
                      info.thermalState == .nominal || info.thermalState == .fair,
                      CloudIndexBudget.available()
                else { continue }
                copyNext(destination: rule.destination, key: rule.next)
            } catch { return }
        }
    }

    func setCopy(_ mode: CopyMode, destination: GalleryDestinationKey) {
        do {
            try send([
                "type": .string("setAutoCopy"), "mode": .from(mode), "destination": .from(destination),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    func repairRaw(_ gap: RawGap, sceneID: String) {
        let destination = GalleryDestinationKey(provider: gap.jpeg.provider, scope: gap.jpeg.scope)
        copyNext(destination: destination, key: gap.source, repair: gap, sceneID: sceneID)
    }

    private func copyNext(
        destination: GalleryDestinationKey, key: AssetKey?, repair: RawGap? = nil, sceneID: String? = nil
    ) {
        do {
            var event: [String: JSONValue] = try [
                "type": .string("copyNext"), "destination": .from(destination),
                "keys": .from(key.map { [$0] } ?? []), "id": .string(UUID().uuidString),
                "now": .number(Date().timeIntervalSince1970),
            ]
            if let repair {
                event["repair"] = try .from(repair)
            }
            send(event, confirmationSceneID: sceneID) { [weak self] success in
                if success, repair != nil {
                    self?.deferredRefreshes.library = true
                } else if success, key != nil {
                    self?.copiesNeedRefresh = true
                }
            }
        } catch { errorMessage = error.userFacingMessage }
    }
}

private extension CopyMode {
    var title: String {
        switch self {
        case .off: "オフ"
        case .newOnly: "これから一覧に追加される写真・動画"
        case .includeExisting: "既存の写真・動画も含める"
        case .rawThenNew: "不足RAWを補完し、今後の写真・動画もコピー"
        case .rawGaps: "JPEGだけ保存済みのRAWを補完"
        }
    }
}

struct AutomaticCopySettings: View {
    @ObservedObject var model: LibraryModel
    let destination: GalleryDestinationKey
    @Environment(\.dismiss) private var dismiss
    @State private var sceneID = UUID().uuidString
    @State private var proposed: CopyMode?

    private var rule: CopyStatus? {
        model.libraryInfo?.autoCopies.first { $0.destination == destination }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Apple Photos → " + model.connectionTitle(destination)) {
                    Text("自動コピー・" + (rule?.mode ?? .off).title).font(.headline)
                    if let rule {
                        Text("コピー確認済み \(rule.copied) 件・見送り \(rule.skipped) 件")
                        if rule.paused, model.isBusy {
                            Text("コピーの処理中です。")
                        } else if rule.paused {
                            Text("中断または失敗したため停止中。転送履歴と保存先の状態を確認してください。未確定の書き込みは自動再送しません。")
                                .foregroundStyle(.orange)
                            Button("確認して再開") { proposed = rule.mode }
                        } else if !rule.available {
                            Text("写真のフルアクセスと接続先の一覧を確認してください。")
                        }
                        Button("自動コピーをオフにする") { model.setCopy(.off, destination: destination) }
                    }
                    ForEach(CopyMode.allCases, id: \.self) { mode in
                        let immichOnly = mode == .rawGaps || mode == .rawThenNew
                        if mode != .off, mode != rule?.mode, !immichOnly || destination.provider == .immich {
                            Button(mode.title) { proposed = mode }
                        }
                    }
                    Text("アプリの使用中に、通常一覧の原本を1件ずつコピーします。iCloudからの取得と通信・保存容量が必要です。削除は同期しません。")
                        .font(.caption)
                    if destination.provider == .amazon {
                        Text("Amazon Photosで保存を確認できない形式やLive Photoは変換せず停止します。保存先にはImmichも選べます。").font(.caption)
                    }
                }.disabled(model.isBusy)
                if destination.provider == .immich {
                    RawGapList(model: model, destination: destination, sceneID: sceneID)
                }
                if let error = model.errorMessage {
                    Text(error).foregroundStyle(.red)
                }
            }
            .navigationTitle("自動コピーと原本の確認")
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
            .alert(
                "自動コピーを開始しますか？",
                isPresented: Binding(
                    get: { proposed != nil },
                    set: {
                        if !$0 {
                            proposed = nil
                        }
                    }
                ),
                presenting: proposed
            ) { mode in
                Button("開始") { model.setCopy(mode, destination: destination) }
                Button("キャンセル", role: .cancel) {}
            } message: { mode in
                Text(
                    "Apple Photos → \(model.connectionTitle(destination))\n\(mode.title)\n位置情報などを含む原本を送信します。Apple Photosの原本は残ります。"
                )
            }
        }
        .showsLibraryErrors(of: model)
        #if os(macOS)
            .background(NativeScenePresentationAnchor(sceneID: sceneID))
            .frame(minWidth: 560, minHeight: 540)
        #endif
    }
}

struct RepairRawButton: View {
    @ObservedObject var model: LibraryModel
    let gap: RawGap
    let sceneID: String
    @State private var confirming = false

    private var resuming: Bool {
        gap.resumeRaw != nil
    }

    var body: some View {
        Button((resuming ? "送信済みRAWの確認を再開・" : "Immichに不足RAWをコピー・") + gap.name) { confirming = true }
            .accessibilityIdentifier("repairMissingRaw")
            .disabled(model.isBusy)
            .alert(resuming ? "送信済みの原本を確認しますか？" : "不足しているRAWをコピーしますか？", isPresented: $confirming) {
                Button(resuming ? "確認してスタックにする" : "コピーしてスタックにする") {
                    model.repairRaw(gap, sceneID: sceneID)
                }
                Button("キャンセル", role: .cancel) {}
            } message: {
                let target = GalleryDestinationKey(provider: gap.jpeg.provider, scope: gap.jpeg.scope)
                let size = ByteCountFormatter.string(fromByteCount: gap.bytes, countStyle: .file)
                if resuming {
                    Text("\(model.connectionTitle(target)) の \(gap.name) とJPEGを再送せず照合し、スタックの作成を再開します。")
                } else {
                    Text(
                        "\(model.connectionTitle(target)) に \(gap.name)（\(size)）を送り、既存のJPEGと組にします。Apple Photosの原本は残ります。"
                    )
                }
            }
    }
}

private struct RawGapList: View {
    @ObservedObject var model: LibraryModel
    let destination: GalleryDestinationKey
    let sceneID: String
    @State private var search = ""
    @State private var page: RawGapPage?
    @State private var error: String?
    @State private var after: Int64 = 0

    var body: some View {
        Section("Immichの不足RAWと中断したコピー") {
            Text("原本照合済みで、スタックに入っていないJPEGが1件だけある組を表示します。")
                .font(.caption)
            TextField("原本のファイル名で検索", text: $search)
                .accessibilityIdentifier("rawGapSearch")
                .onChange(of: search) { after = 0 }
            if let error {
                Text(error)
            } else if let page {
                ForEach(page.gaps, id: \.source) { gap in
                    RepairRawButton(model: model, gap: gap, sceneID: sceneID)
                }
                if page.gaps.isEmpty {
                    Text("このページに該当する写真はありません。")
                }
                if let more = page.more {
                    Button("次のページ") { after = more }
                }
                if after != 0 {
                    Button("先頭へ戻る") { after = 0 }
                }
            } else {
                ProgressView()
            }
        }
        .task(id: [String(model.catalogSeq), String(after), search, String(model.isBusy)]) {
            page = nil
            error = nil
            guard !model.isBusy, let query = model.query else { return }
            do {
                try await Task.sleep(for: .milliseconds(250))
                let result = try await query.rawGaps(.init(after: after, destination: destination, search: search))
                try Task.checkCancellation()
                page = result
            } catch {
                if !Task.isCancelled {
                    self.error = "フルアクセスと接続を確認し、一覧を更新してください。"
                }
            }
        }
    }
}
