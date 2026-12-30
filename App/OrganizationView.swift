import SuwopShell
import SwiftUI

/// Rust supplies every group and its physical members. This screen only presents them.
struct OrganizationBrowserView: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String

    @State private var places = RowPages<RecordGroupSummary>()
    @State private var dates: [RecordGroupSummary] = []
    @State private var duplicates = RowPages<RecordGroupSummary>()
    @State private var reference: OrganizationDate?

    private func load() async {
        let date = OrganizationDate(.now)
        await model.reading { query in
            let years = try await query.organizationRecollections(.init(reference: date))
            try Task.checkCancellation()
            reference = date
            dates = years
        }
        await model.reload(places, placePage)
        await model.reload(duplicates, duplicatePage)
    }

    private func placePage(
        _ query: LibraryQuery, after last: RecordGroupSummary?, limit: Int64
    ) async throws -> [RecordGroupSummary] {
        var after: Int64?
        if case let .place(cell) = last?.group {
            after = cell.cell
        }
        return try await query.organizationPlaces(.init(after: after, limit: limit))
    }

    private func duplicatePage(
        _ query: LibraryQuery, after last: RecordGroupSummary?, limit: Int64
    ) async throws -> [RecordGroupSummary] {
        var after: String?
        if case let .duplicate(group) = last?.group {
            after = group.signature
        }
        return try await query.organizationDuplicates(.init(after: after, limit: limit))
    }

    var body: some View {
        List {
            Section {
                Text("位置情報を近い座標でまとめています。地名や施設の特定は行いません。")
                    .foregroundStyle(.secondary)
                ForEach(places.rows, id: \.identifier) { row in
                    if let latitude = row.latitude, let longitude = row.longitude {
                        let title = coordinate(latitude, longitude)
                        link(row, title: title, prefix: "organizationPlace") {
                            OrganizationPhotosScreen(model: model, group: row, title: title, sceneID: sceneID)
                        }
                    }
                }
                MoreRows(model: model, pages: places, read: placePage)
                if places.rows.isEmpty {
                    Text("位置情報のある写真はありません")
                }
            } header: { Label("撮影場所", systemImage: "mappin.and.ellipse") }
            Section {
                if let reference {
                    Text("\(reference.month)月\(reference.day)日 · \(reference.timeZone)").font(.caption)
                }
                ForEach(dates, id: \.identifier) { row in
                    let title = "\(row.identifier)年"
                    link(row, title: title, prefix: "organizationRecollection") {
                        OrganizationPhotosScreen(model: model, group: row, title: title, sceneID: sceneID)
                    }
                }
                if dates.isEmpty {
                    Text("過去の同じ日に撮影した写真はありません")
                }
            } header: { Label("この日の思い出", systemImage: "calendar") }
            Section {
                Text("登録された原本情報が一致するコピーです。写真の編集・説明・アルバムなどは異なる場合があります。ここでは確認だけ行い、削除・統合は行いません。")
                    .foregroundStyle(.secondary)
                ForEach(duplicates.rows, id: \.identifier) { row in
                    link(row, title: "一致する原本", unit: "コピー", prefix: "organizationDuplicate") {
                        OrganizationCopiesScreen(model: model, group: row, sceneID: sceneID)
                    }
                }
                MoreRows(model: model, pages: duplicates, read: duplicatePage)
                if duplicates.rows.isEmpty {
                    Text("登録された原本情報が一致するコピーはありません")
                }
            } header: { Label("重複コピーの確認", systemImage: "doc.on.doc") }
            Section("検索について") {
                Text("写真の内容の検索は「検索」タブで、対応モデルを利用できる場合に使えます。端末上での顔認識は行いません。")
                    .foregroundStyle(.secondary)
            }
        }
        .navigationTitle("見つける")
        .accessibilityIdentifier("organizationBrowser")
        .task(id: model.catalogSeq) { await load() }
        .task {
            guard !Task.isCancelled else { return }
            model.refreshOrganization()
        }
        .toolbar {
            Button("更新", systemImage: "arrow.clockwise") { model.refreshOrganization() }
                .disabled(model.isBusy)
        }
    }

    private func link(
        _ row: RecordGroupSummary,
        title: String,
        unit: String = "枚",
        prefix: String,
        @ViewBuilder destination: @escaping () -> some View
    ) -> some View {
        NavigationLink(destination: destination) {
            OrganizationRow(model: model, cover: row.cover, title: title, detail: "\(row.count.formatted()) \(unit)")
        }.accessibilityIdentifier("\(prefix)-\(row.identifier)")
    }

    private func coordinate(_ latitude: Double, _ longitude: Double) -> String {
        "緯度 \(latitude.formatted(.number.precision(.fractionLength(2))))、経度 \(longitude.formatted(.number.precision(.fractionLength(2))))"
    }
}

struct OrganizationRow: View {
    let model: LibraryModel
    let cover: PreviewRef?
    let title: String
    let detail: String

    var body: some View {
        HStack(spacing: 12) {
            CoverImage(model: model, cover: cover).frame(width: 56, height: 56).clipShape(.rect(cornerRadius: 8))
            VStack(alignment: .leading, spacing: 4) {
                Text(title).fixedSize(horizontal: false, vertical: true)
                Text(detail).font(.caption).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}
