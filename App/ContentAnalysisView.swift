import SuwopShell
import SwiftUI

struct ContentAnalysisView: View {
    @ObservedObject var semantic: SemanticSearchModel

    private var analyzed: Int64 {
        semantic.status?.indexed ?? 0
    }

    private var remaining: Int64 {
        semantic.status?.awaitingEmbeddings ?? 0
    }

    var body: some View {
        Form {
            Section {
                progress
                controls
            } footer: {
                Text("写真の解析はこの端末だけで行い、写真を外部へ送りません。モデルはアプリに含まれています。撮影地の名前を調べるときだけ、撮影場所の座標を Apple に送ります。")
            }
            Section {
                Picker("精度と容量", selection: $semantic.dimensions) {
                    Text("256次元・容量を節約").tag(UInt32(256))
                    Text("512次元・情報量を優先").tag(UInt32(512))
                }.disabled(semantic.busy)
                    .accessibilityIdentifier("semanticDimensions")
                Picker("解析のメモリ予算", selection: $semantic.budgetMiB) {
                    Text("1 GB").tag(1024)
                    Text("1.5 GB").tag(1536)
                    Text("2 GB").tag(2048)
                }.disabled(semantic.busy)
                    .onChange(of: semantic.budgetMiB) { _, _ in
                        Task { await semantic.persistBudget() }
                    }
            } header: { Text("設定") } footer: {
                Text("予算を超えそうなときは、次の写真へ進まず停止します。")
            }
            if let findings = semantic.findings {
                PhotoReadingSection(reading: findings.reading)
                PhotoPlacesSection(places: findings.places)
            }
            if semantic.status != nil, !semantic.busy {
                Section {
                    Button("検索データを作り直す") { semantic.start(rebuild: true) }
                        .disabled(semantic.unavailable != nil)
                        .accessibilityIdentifier("rebuildInference")
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("写真の内容の解析")
        .onChange(of: semantic.dimensions) { _, _ in Task { await semantic.selectDimensions() } }
    }

    private var progress: some View {
        VStack(alignment: .leading, spacing: 8) {
            if semantic.status != nil {
                ProgressView(value: Double(analyzed), total: Double(max(1, analyzed + remaining)))
                Text("\(analyzed.formatted()) 枚を解析済み・残り \(remaining.formatted()) 枚")
            }
            Text(semantic.message).font(.subheadline).foregroundStyle(.secondary)
            if let skipped = semantic.status?.skipped, skipped > 0 {
                Text("解析から除外 \(skipped.formatted()) 枚").font(.subheadline).foregroundStyle(.secondary)
                    .accessibilityIdentifier("skippedInferenceCount")
            }
            if semantic.preparingSearch {
                ProgressView("内容の検索を準備中…").font(.subheadline)
                    .accessibilityIdentifier("semanticModelPreparing")
            }
        }
    }

    @ViewBuilder private var controls: some View {
        if semantic.analyzing {
            Button("解析を中断") { Task { await semantic.pause() } }
                .accessibilityIdentifier("pauseInference")
        } else if !semantic.busy {
            if semantic.inference?.failedJob != nil {
                Button("読み込めない写真を解析から除外して続ける") { semantic.excludeFailed() }
                    .accessibilityIdentifier("excludeFailedInference")
                Text("元の写真は残ります。検索データを作り直すと再試行します。")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Button(semantic.inference == nil ? "解析を開始" : "解析を再開") { semantic.start() }
                .disabled(semantic.unavailable != nil)
                .accessibilityIdentifier("resumeInference")
        }
    }
}
