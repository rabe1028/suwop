import MapKit
import SuwopShell
import SwiftUI

struct PhotoMapScreen: View {
    private struct Reading: Equatable {
        let region: PhotoMap?
        let catalog: Int64

        static func == (one: Self, other: Self) -> Bool {
            one.catalog == other.catalog && one.region?.latitude == other.region?.latitude
                && one.region?.longitude == other.region?.longitude
                && one.region?.latitudeSpan == other.region?.latitudeSpan
                && one.region?.longitudeSpan == other.region?.longitudeSpan
                && one.region?.across == other.region?.across
        }
    }

    @ObservedObject var model: LibraryModel
    var focus: CLLocationCoordinate2D?
    let sceneID: String
    @State private var camera: MapCameraPosition?
    @State private var isEmpty = false
    @State private var region: MKCoordinateRegion?
    @State private var width: CGFloat = 0
    @State private var groups: [RecordGroupSummary] = []
    @State private var opened: RecordGroupSummary?
    @ScaledMetric private var pin: CGFloat = 60

    private var request: PhotoMap? {
        region.flatMap { PhotoMap($0, across: Int(width / min(pin, 96))) }
    }

    var body: some View {
        content
            .navigationTitle("地図")
            .inlineTitle()
            .onGeometryChange(for: CGFloat.self, of: \.size.width) { width = $0 }
            .navigationDestination(isPresented: Binding(get: { opened != nil }, set: { opened = $0 ? opened : nil })) {
                if let opened {
                    PhotoListScreen(
                        model: model,
                        title: "この範囲の写真",
                        spec: .records(opened.group),
                        sceneID: sceneID,
                        canBeWithdrawn: true
                    )
                }
            }
            .task(id: model.catalogSeq) { await open() }
            .task(id: Reading(region: request, catalog: model.catalogSeq)) {
                guard let request else { return }
                if !groups.isEmpty {
                    try? await Task.sleep(for: .milliseconds(150))
                }
                guard !Task.isCancelled else { return }
                await model.reading { query in
                    let found = try await query.photoMap(request)
                    try Task.checkCancellation()
                    groups = found
                }
            }
    }

    @ViewBuilder private var content: some View {
        if let camera {
            Map(position: Binding(get: { camera }, set: { self.camera = $0 })) {
                ForEach(groups, id: \.identifier) { group in
                    if let latitude = group.latitude, let longitude = group.longitude {
                        Annotation("", coordinate: .init(latitude: latitude, longitude: longitude)) {
                            PhotoMapPin(model: model, group: group, size: min(pin, 96)) { opened = group }
                        }
                    }
                }
            }
            .onMapCameraChange(frequency: .onEnd) { region = $0.region }
            .accessibilityIdentifier("photoMap")
        } else if isEmpty {
            ContentUnavailableView(
                "位置情報のある写真はありません",
                systemImage: "map",
                description: Text("位置情報のある写真を読み込むと、撮影した場所に表示します。")
            )
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func open() async {
        guard camera == nil else { return }
        if let focus {
            camera = .region(.init(center: focus, span: .init(latitudeDelta: 0.05, longitudeDelta: 0.05)))
            return
        }
        await model.reading { query in
            let extent = try await PhotoMapExtent { region in
                guard let request = PhotoMap(region, across: PhotoMapExtent.across) else { return [] }
                return try await query.photoMap(request).compactMap(\.coordinate)
            }.find()
            try Task.checkCancellation()
            camera = extent.map { .region($0) }
            isEmpty = extent == nil
        }
    }
}

struct NearbyPhotosScreen: View {
    let model: LibraryModel
    let latitude: Double
    let longitude: Double
    let sceneID: String

    var body: some View {
        PhotoListScreen(
            model: model,
            title: "近くの写真",
            spec: .records(.nearby(.init(latitude: latitude, longitude: longitude))),
            sceneID: sceneID,
            canBeWithdrawn: true
        )
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                NavigationLink {
                    PhotoMapScreen(
                        model: model, focus: .init(latitude: latitude, longitude: longitude), sceneID: sceneID
                    )
                } label: { Label("地図", systemImage: "map") }
                    .accessibilityIdentifier("nearbyPhotoMap")
            }
        }
    }
}

private struct PhotoMapPin: View {
    let model: LibraryModel
    let group: RecordGroupSummary
    let size: CGFloat
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            CoverImage(model: model, cover: group.cover)
                .frame(width: size, height: size)
                .clipShape(.rect(cornerRadius: 10))
                .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(.white, lineWidth: 2) }
                .overlay(alignment: .topTrailing) {
                    if group.count > 1 {
                        Text(group.count.formatted())
                            .font(.caption.bold())
                            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                            .foregroundStyle(.white)
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .background(.blue, in: .capsule)
                            .offset(x: 8, y: -8)
                    }
                }
                .shadow(radius: 2)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("この付近の写真 \(group.count.formatted()) 枚")
        .accessibilityIdentifier("photoMapGroup-\(group.identifier)")
    }
}

extension PhotoMap {
    init?(_ region: MKCoordinateRegion, across: Int) {
        guard CLLocationCoordinate2DIsValid(region.center), across > 0,
              region.span.latitudeDelta > 0, region.span.longitudeDelta > 0 else { return nil }
        self.init(
            across: Int64(min(across, 20)),
            latitude: region.center.latitude,
            latitudeSpan: region.span.latitudeDelta,
            longitude: region.center.longitude,
            longitudeSpan: region.span.longitudeDelta
        )
    }
}

private extension RecordGroupSummary {
    var coordinate: CLLocationCoordinate2D? {
        guard let latitude, let longitude else { return nil }
        return CLLocationCoordinate2D(latitude: latitude, longitude: longitude)
    }
}
