import SuwopShell
import SwiftUI
import UniformTypeIdentifiers

struct SharedIndexView: View {
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var id = UUID()
    @State private var working: Task<Void, Never>?
    @State private var output: IndexTransfer.Output?
    @State private var picking = false
    @State private var code = ""
    @State private var status = ""
    @State private var reset = false
    @State private var reused: Int64?
    private let transfer = IndexTransfer()

    var body: some View {
        NavigationStack {
            Form {
                Section("別の端末へ送る") {
                    Text("照合済みの写真と指紋が一致した候補の索引を暗号化します。写真本体と接続情報は含みません。")
                    if let output {
                        ShareLink(item: output.url) { Text("索引を共有（\(output.count) 件）") }
                        #if os(macOS)
                            Button("Finderで表示") { NSWorkspace.shared.activateFileViewerSelecting([output.url]) }
                        #endif
                        Text("解除コードは別に渡してください。この画面を閉じるとコードと一時ファイルを削除します。")
                        Text(output.code).monospaced().textSelection(.enabled).privacySensitive()
                    } else {
                        Button("共有ファイルを作成") { run(.export) }
                    }
                }
                Section("この端末で使う") {
                    Text("AirDropやTaildropで受け取ったファイルを選択します。同じiCloud写真のうち、構成が一致する原本の自動照合を省きます。")
                    SecureField("送信元の解除コード", text: $code)
                        .autocorrectionDisabled()
                    Button("索引を読み込む…") { picking = true }.disabled(code.isEmpty)
                    if let reused {
                        Text("自動照合を省く写真・動画　\(reused) 件")
                        if reused > 0 {
                            Button("共有索引の利用をやめる") { reset = true }
                        }
                    }
                    Text("この端末で原本を確認するまで未照合のままです。共有索引は削除や移動の根拠には使いません。")
                }
                if working != nil {
                    ProgressView()
                }
                if !status.isEmpty {
                    Text(status)
                }
            }
            .formStyle(.grouped)
            .disabled(working != nil || model.isBusy)
            .navigationTitle("照合索引を共有")
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
            .fileImporter(isPresented: $picking, allowedContentTypes: [.data]) { result in
                if case let .success(url) = result {
                    run(.load(url))
                } else {
                    status = "ファイルを開けませんでした。"
                }
            }
            .confirmationDialog("共有索引の利用をやめますか？", isPresented: $reset) {
                Button("この端末で通常の自動照合に戻す") { run(.reset) }
            }
        }
        #if os(macOS)
        .frame(minWidth: 540, minHeight: 540)
        #endif
        .task {
            model.automaticIndex.transfer(id, active: true, library: model)
            reused = try? await model.query?.sharedIndexPage(after: 0).reused
        }
        .onDisappear {
            working?.cancel()
            if let output {
                try? FileManager.default.removeItem(at: output.url)
            }
            output = nil
            code = ""
            model.automaticIndex.transfer(id, active: false, library: model)
        }
    }

    private enum Action { case export, load(URL), reset }

    private func run(_ action: Action) {
        guard working == nil, let query = model.query, let runtime = model.runtime else { return }
        status = "準備中…"
        working = Task {
            defer { working = nil }
            do {
                switch action {
                case .export:
                    let file = try await transfer.export(query) { count in status = "作成中　\(count) 件" }
                    guard !Task.isCancelled else {
                        try? FileManager.default.removeItem(at: file.url)
                        return
                    }
                    output = file
                    status = ""
                    return
                case let .load(url):
                    try await transfer.apply(url, code: code, runtime: runtime) { count in status = "照合中　\(count) 件" }
                    code = ""
                case .reset:
                    try await transfer.commit([], clear: true, runtime: runtime)
                }
                reused = try await query.sharedIndexPage(after: 0).reused
                status = "処理が完了しました。"
            } catch {
                status = "処理が中断されました。ファイル・解除コード・写真へのアクセスを確認してください。適用済みの分は残ります。"
                reused = try? await query.sharedIndexPage(after: 0).reused
            }
        }
    }
}
