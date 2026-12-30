import MapKit
import SuwopShell
import SwiftUI

struct OrganizationPhotosScreen: View {
    let model: LibraryModel
    let group: RecordGroupSummary
    let title: String
    let sceneID: String
    @State private var showsPlace = false

    private var place: CLLocationCoordinate2D? {
        guard let latitude = group.latitude, let longitude = group.longitude else { return nil }
        return CLLocationCoordinate2D(latitude: latitude, longitude: longitude)
    }

    var body: some View {
        PhotoListScreen(model: model, title: title, spec: .records(group.group), sceneID: sceneID, canBeWithdrawn: true)
            .toolbar {
                if place != nil {
                    ToolbarItem(placement: .primaryAction) {
                        Button("撮影エリア", systemImage: "map") { showsPlace = true }
                            .accessibilityIdentifier("organizationPlace")
                    }
                }
            }
            .sheet(isPresented: $showsPlace) {
                if let place {
                    OrganizationPlaceSheet(place: place, title: title)
                }
            }
    }
}

private struct OrganizationPlaceSheet: View {
    let place: CLLocationCoordinate2D
    let title: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Map(initialPosition: .region(MKCoordinateRegion(
                center: place, span: MKCoordinateSpan(latitudeDelta: 0.04, longitudeDelta: 0.04)
            ))) {
                Marker("おおよその撮影エリア", coordinate: place)
            }
            .accessibilityLabel("おおよその撮影エリア。\(title)")
            .accessibilityIdentifier("organizationPlaceMap")
            .safeAreaInset(edge: .bottom) {
                Text("マーカーは近い座標でまとめたエリアの代表位置です。個々の写真の正確な撮影地点を示しません。")
                    .font(.caption).foregroundStyle(.secondary).padding()
            }
            .navigationTitle("撮影エリア")
            .inlineTitle()
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
        }
    }
}

struct OrganizationPersonScreen: View {
    @ObservedObject var model: LibraryModel
    let id: String
    let sceneID: String
    @State private var photos: [Int64]?

    private struct Members: Equatable {
        let keys: [AssetKey]
        let catalog: Int64
    }

    private var person: OrganizationPersonGroup? {
        model.view?.people.person(id)
    }

    var body: some View {
        Group {
            if person != nil, photos == nil {
                ProgressView()
            } else if let person, let photos, !photos.isEmpty {
                PhotoListScreen(
                    model: model,
                    title: person.title,
                    spec: .records(.assets(.init(ids: photos))),
                    sceneID: sceneID,
                    canBeWithdrawn: true
                )
            } else {
                ScrollView { OrganizationUnavailableContent(title: "このグループを表示できません") }
                    .navigationTitle("写真")
            }
        }
        .task(id: Members(keys: person?.members.map(\.key) ?? [], catalog: model.catalogSeq)) {
            guard let keys = person?.members.map(\.key), !keys.isEmpty else { return photos = [] }
            await model.reading { photos = try await $0.assetTiles(.init(keys: keys)).map(\.asset) }
            if !Task.isCancelled {
                photos = photos ?? []
            }
        }
    }
}

struct OrganizationUnavailableContent: View {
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
