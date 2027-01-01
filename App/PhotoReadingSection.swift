import SuwopShell
import SwiftUI

struct PhotoReadingSection: View {
    @ObservedObject var reading: InsightWorker

    var body: some View {
        Section {
            InsightProgressRow(worker: reading, unit: "読み取り済み", failure: "読み取れなかった写真")
            InsightControls(
                worker: reading,
                start: "読み取りを開始",
                resume: "読み取りを再開",
                stop: "読み取りを中断",
                identifier: "PhotoReading"
            )
        } header: {
            Text("写真の中の文字と場面")
        } footer: {
            Text("看板やレシートの文字、写っているもの、QR コードの有無を、この端末の中だけで調べます。QR コードの内容は保存しません。")
        }
        .task { await reading.refresh() }
    }
}

struct InsightProgressRow: View {
    @ObservedObject var worker: InsightWorker
    let unit: String
    let failure: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let progress = worker.progress {
                let looked = progress.done + progress.failed
                ProgressView(value: Double(looked), total: Double(max(1, looked + progress.pending)))
                Text("\(progress.done.formatted()) 枚を\(unit)・残り \(progress.pending.formatted()) 枚")
                if progress.failed > 0 {
                    Text("\(failure) \(progress.failed.formatted()) 枚").foregroundStyle(.secondary)
                }
            }
            if let message = worker.message {
                Text(message).foregroundStyle(.secondary)
            }
        }
        .font(.subheadline)
    }
}

struct InsightControls: View {
    @ObservedObject var worker: InsightWorker
    let start: String
    let resume: String
    let stop: String
    let identifier: String

    private var hasBegun: Bool {
        worker.progress.map { $0.done + $0.failed > 0 } ?? false
    }

    var body: some View {
        if worker.isOn, worker.isRunning {
            Button(stop) { Task { await worker.stop() } }
                .accessibilityIdentifier("pause\(identifier)")
        } else if worker.progress?.pending != 0 {
            Button(hasBegun ? resume : start) { worker.start() }
                .accessibilityIdentifier("resume\(identifier)")
        }
        if !worker.isRunning, let failed = worker.progress?.failed, failed > 0 {
            Button("失敗した写真をもう一度調べる") { Task { await worker.retryFailed() } }
                .accessibilityIdentifier("retry\(identifier)")
        }
    }
}
