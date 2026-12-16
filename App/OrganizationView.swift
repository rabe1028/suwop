import MapKit
import SuwopShell
import SwiftUI

/// Rust supplies every group and its physical members. This screen only presents them.
struct OrganizationBrowserView: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String

    @State private var placeAfter: Int64?
    @State private var duplicateAfter: String?
    @State private var places: [RecordGroupSummary] = []
    @State private var dates: [RecordGroupSummary] = []
    @State private var duplicates: [RecordGroupSummary] = []
    @State private var reference: OrganizationDate?

    private func load() async {
        guard let query = model.query else { return }
        let calendar = Calendar(identifier: .gregorian)
        let today = Date()
        let date = OrganizationDate(
            day: Int64(calendar.component(.day, from: today)),
            month: Int64(calendar.component(.month, from: today)),
            timeZone: calendar.timeZone.identifier,
            year: Int64(calendar.component(.year, from: today))
        )
        do {
            let locations = try await query.organizationPlaces(.init(after: placeAfter, limit: 100))
            let years = try await query.organizationRecollections(.init(reference: date))
            let copies = try await query.organizationDuplicates(.init(after: duplicateAfter, limit: 100))
            try Task.checkCancellation()
            reference = date
            places = locations
            dates = years
            duplicates = copies
        } catch {
            if !Task.isCancelled {
                model.errorMessage = error.userFacingMessage
            }
        }
    }

    var body: some View {
        List {
            if let people = model.view?.people {
                peopleSection(people)
            }
            Section {
                Text("位置情報を近い座標でまとめています。地名や施設の特定は行いません。")
                    .foregroundStyle(.secondary)
                ForEach(places, id: \.identifier) { row in
                    if let latitude = row.latitude, let longitude = row.longitude {
                        link(row, title: coordinate(latitude, longitude), prefix: "organizationPlace")
                    }
                }
                if placeAfter != nil {
                    Button("最初に戻る") { placeAfter = nil }
                }
                if places.count == 100, case let .place(cell) = places.last?.group {
                    Button("次の撮影場所") { placeAfter = cell.cell }
                }
                if places.isEmpty {
                    Text("位置情報のある写真はありません")
                }
            } header: { Label("撮影場所", systemImage: "mappin.and.ellipse") }
            Section {
                if let reference {
                    Text("\(reference.month)月\(reference.day)日 · \(reference.timeZone)").font(.caption)
                }
                ForEach(dates, id: \.identifier) { row in
                    link(row, title: "\(row.identifier)年", prefix: "organizationRecollection")
                }
                if dates.isEmpty {
                    Text("過去の同じ日に撮影した写真はありません")
                }
            } header: { Label("この日の思い出", systemImage: "calendar") }
            Section {
                Text("登録された原本情報が一致するコピーです。写真の編集・説明・アルバムなどは異なる場合があります。ここでは確認だけ行い、削除・統合は行いません。")
                    .foregroundStyle(.secondary)
                ForEach(duplicates, id: \.identifier) { row in
                    link(row, title: "一致する原本", prefix: "organizationDuplicate")
                }
                if duplicateAfter != nil {
                    Button("最初に戻る") { duplicateAfter = nil }
                }
                if duplicates.count == 100, case let .duplicate(group) = duplicates.last?.group {
                    Button("次の重複コピー") { duplicateAfter = group.signature }
                }
                if duplicates.isEmpty {
                    Text("登録された原本情報が一致するコピーはありません")
                }
            } header: { Label("重複コピーの確認", systemImage: "doc.on.doc") }
            Section("検索について") {
                Text("写真の内容の検索は「検索」タブで、対応モデルを利用できる場合に使えます。人物の分類は Immich が提供する情報を読み込みます。端末上での顔認識は行いません。")
                    .foregroundStyle(.secondary)
            }
        }
        .navigationTitle("見つける")
        .accessibilityIdentifier("organizationBrowser")
        .task(id: "\(model.catalogSeq)|\(placeAfter ?? .min)|\(duplicateAfter ?? "")") { await load() }
        .task {
            guard !Task.isCancelled else { return }
            model.refreshOrganization()
        }
        .toolbar {
            Button("更新", systemImage: "arrow.clockwise") { model.refreshOrganization() }
                .disabled(model.isBusy)
        }
    }

    private func peopleSection(_ people: OrganizationPeopleView) -> some View {
        Section {
            Text("Immich で分類された人物と、現在表示できる写真だけを読み込みます。")
                .foregroundStyle(.secondary)
            Button(people.loading ? "人物情報を読み込み中…" : "Immich の人物を読み込む", systemImage: "person.crop.rectangle.stack") {
                model.browseOrganizationPeople()
            }.disabled(model.isBusy || people.loading || reference == nil)
                .accessibilityIdentifier("organizationLoadPeople")
            if let error = people.error {
                Text(error).foregroundStyle(.secondary).accessibilityIdentifier("organizationPeopleError")
            }
            if people.partialCoverage {
                Text("確認対象は最大2,000コピーです。一部の写真のみ確認しました。")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if people.truncated {
                Text("表示上限に達したため、一部の人物・写真を表示しています。")
                    .font(.caption).foregroundStyle(.secondary)
            }
            ForEach(people.groups, id: \.id) { person in
                NavigationLink {
                    members(.person(person.id))
                } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(person.name.isEmpty ? "名前のない人物" : person.name).fixedSize(horizontal: false, vertical: true)
                        Text("表示できるコピー \(person.members.count) 件")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }.accessibilityIdentifier("organizationPerson-\(person.personID)")
            }
            if people.loaded, people.groups.isEmpty, people.error == nil {
                Text("確認した写真に、表示できる人物情報はありません")
            }
        } header: { Label("Immich の人物", systemImage: "person.2") }
    }

    private func link(_ row: RecordGroupSummary, title: String, prefix: String) -> some View {
        NavigationLink { members(.group(row, title)) } label: { groupLabel(title, count: Int(row.count)) }
            .accessibilityIdentifier("\(prefix)-\(row.identifier)")
    }

    private func coordinate(_ latitude: Double, _ longitude: Double) -> String {
        "緯度 \(latitude.formatted(.number.precision(.fractionLength(2))))、経度 \(longitude.formatted(.number.precision(.fractionLength(2))))"
    }

    private func groupLabel(_ title: String, count: Int) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).fixedSize(horizontal: false, vertical: true)
            Text("\(count) コピー").font(.caption).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    private func members(_ reference: OrganizationGroupReference) -> some View {
        OrganizationMembersView(model: model, reference: reference, sceneID: sceneID)
    }
}

private struct OrganizationMembersView: View {
    @ObservedObject var model: LibraryModel
    let reference: OrganizationGroupReference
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

    @State private var rows: [RecordEntry] = []
    @State private var after: Int64?

    private var members: [OrganizationMember] {
        switch reference {
        case .group: rows.map(\.member)
        case .person: reference.person(in: model.view?.people)?.members ?? []
        }
    }

    private var title: String {
        switch reference {
        case let .group(_, label): label
        case .person: reference.person(in: model.view?.people)?.name ?? "写真"
        }
    }

    var body: some View {
        List {
            if members.isEmpty {
                OrganizationUnavailableContent(title: "このグループを表示できません")
            } else {
                if case let .group(place, _) = reference, let lat = place.latitude, let lon = place.longitude {
                    Section {
                        Map(initialPosition: .region(MKCoordinateRegion(
                            center: CLLocationCoordinate2D(latitude: lat, longitude: lon),
                            span: MKCoordinateSpan(latitudeDelta: 0.04, longitudeDelta: 0.04)
                        )), interactionModes: []) {
                            Marker("おおよその撮影エリア", coordinate: CLLocationCoordinate2D(
                                latitude: lat, longitude: lon
                            ))
                        }
                        .frame(height: 200)
                        .accessibilityLabel("おおよその撮影エリア。\(title)")
                        .accessibilityIdentifier("organizationPlaceMap")
                        Text("マーカーは近い座標でまとめたエリアの代表位置です。個々の写真の正確な撮影地点を示しません。")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                if after != nil {
                    Button("先頭") { after = nil }
                }
                if rows.count == 100 {
                    Button("次の写真") { after = rows.last?.ordinal }
                }
                ForEach(Array(members.enumerated()), id: \.offset) { _, member in
                    memberButton(member)
                }
            }
        }
        .accessibilityIdentifier("organizationMembers")
        .navigationTitle(members.isEmpty ? "写真" : title)
        .sheet(item: $reviewing) { review in
            OrganizationMemberReview(model: model, member: review.member, sceneID: sceneID)
        }
        .task(id: "\(model.catalogSeq)|\(after ?? -1)") {
            guard case let .group(group, _) = reference, let query = model.query else { return }
            rows = []
            do {
                let page = try await query.organizationRecords(.init(after: after, group: group.group, limit: 100))
                try Task.checkCancellation()
                rows = page
            } catch {
                if !Task.isCancelled {
                    model.errorMessage = error.userFacingMessage
                }
            }
        }
    }

    private func memberButton(_ member: OrganizationMember) -> some View {
        Button {
            Task {
                guard await model.organizationMemberIsCurrent(member), let runtime = model.runtime else { return }
                do {
                    let snapshot = try await runtime.choosePreview(anchor: member.key, key: member.key)
                    model.publish(snapshot)
                    if snapshot.view.error == nil, await model.organizationMemberIsCurrent(member) {
                        reviewing = Review(member: member)
                    }
                } catch { model.errorMessage = error.userFacingMessage }
            }
        } label: {
            VStack(alignment: .leading, spacing: 4) {
                Text(member.name).fixedSize(horizontal: false, vertical: true)
                Text(member.key.provider.title).font(.caption).foregroundStyle(.secondary)
            }
        }.disabled(model.isBusy)
            .accessibilityIdentifier("organizationMember-\(member.key.assetID)")
    }
}

private struct OrganizationUnavailableContent: View {
    let title: String
    var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "photo").font(.largeTitle).foregroundStyle(.secondary)
            Text(title).font(.title2.bold()).fixedSize(horizontal: false, vertical: true)
            Text("写真やアクセス権限が変わりました。戻って整理情報を更新してください。")
                .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .padding()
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
                PhotoViewer(model: model, key: member.key, sceneID: sceneID, organizationReview: true)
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
