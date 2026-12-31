import SuwopShell
import SwiftUI

/// Compares single copies, so it opens them without the actions of the photo that holds them all.
struct OrganizationCopiesScreen: View {
    @ObservedObject var model: LibraryModel
    let group: RecordGroupSummary
    let sceneID: String

    /// The browser can lose its navigation link when access changes. Keep
    /// the review on the visible destination, independent of its list rows.
    private struct Review: Identifiable {
        let member: OrganizationMember
        var id: String {
            member.key.id
        }
    }

    @State private var reviewing: Review?
    @State private var pages = RowPages<RecordEntry>()
    @State private var isRead = false

    var body: some View {
        List {
            if !isRead {
                ProgressView().frame(maxWidth: .infinity)
            } else if pages.rows.isEmpty {
                OrganizationUnavailableContent(title: "このグループを表示できません")
            } else {
                ForEach(pages.rows, id: \.ordinal, content: copy)
                MoreRows(model: model, pages: pages, read: copies)
            }
        }
        .accessibilityIdentifier("organizationMembers")
        .navigationTitle(pages.rows.isEmpty ? "写真" : "一致する原本")
        .sheet(item: $reviewing) { review in
            OrganizationMemberReview(model: model, member: review.member, sceneID: sceneID)
        }
        .task(id: model.catalogSeq) {
            pages.removeAll()
            await model.reload(pages, copies)
            if !Task.isCancelled {
                isRead = true
            }
        }
    }

    private func copies(
        _ query: LibraryQuery, after last: RecordEntry?, limit: Int64
    ) async throws -> [RecordEntry] {
        try await query.organizationRecords(.init(after: last?.ordinal, group: group.group, limit: limit))
    }

    private func copy(_ row: RecordEntry) -> some View {
        Button { Task { await review(row.member) } } label: {
            OrganizationRow(
                model: model, cover: row.preview, title: row.member.name, detail: row.member.key.provider.title
            )
        }
        .buttonStyle(.plain)
        .disabled(model.isBusy)
        .accessibilityIdentifier("organizationMember-\(row.member.key.assetID)")
    }

    private func review(_ member: OrganizationMember) async {
        guard await model.organizationMemberIsCurrent(member), let runtime = model.runtime else { return }
        do {
            let snapshot = try await runtime.choosePreview(anchor: member.key, key: member.key)
            model.publish(snapshot)
            if snapshot.view.error == nil, await model.organizationMemberIsCurrent(member) {
                reviewing = Review(member: member)
            }
        } catch { model.errorMessage = error.userFacingMessage }
    }
}

private struct OrganizationMemberReview: View {
    @ObservedObject var model: LibraryModel
    let member: OrganizationMember
    let sceneID: String
    @Environment(\.dismiss) private var dismiss

    @State private var validation: (seq: Int64, current: Bool)?

    var body: some View {
        let seq = model.catalogSeq
        Group {
            if validation?.seq != seq {
                ProgressView()
            } else if validation?.current == true {
                PhotoViewer(model: model, key: member.key, source: .review, sceneID: sceneID)
            } else {
                ScrollView {
                    VStack(spacing: 16) {
                        OrganizationUnavailableContent(title: "このコピーを表示できません")
                        Button("閉じる") { dismiss() }
                    }.padding()
                }
            }
        }
        .task(id: seq) {
            let current = await model.organizationMemberIsCurrent(member)
            guard !Task.isCancelled, model.catalogSeq == seq else { return }
            validation = (seq, current)
        }
    }
}
