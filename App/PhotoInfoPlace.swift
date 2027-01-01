import MapKit
import SwiftUI

extension EnvironmentValues {
    @Entry var photoPlaceNames: PhotoPlaceNames?
    @Entry var showsMapTiles = true
}

struct PhotoPlaceSection: View {
    let point: PhotoPoint
    let showsMap: Bool

    var body: some View {
        if let destination = point.appleMaps {
            Section {
                if showsMap {
                    PhotoPlaceMap(point: point, destination: destination)
                    NavigationLink(value: PhotoInfoPage.nearby(point)) {
                        Label("近くの写真", systemImage: "photo.on.rectangle.angled")
                    }.accessibilityIdentifier("photoInfoNearby")
                } else {
                    Link(destination: destination) { Label("撮影場所をマップで開く", systemImage: "map") }
                }
            }
        }
    }
}

private struct PhotoPlaceMap: View {
    private static let span = MKCoordinateSpan(latitudeDelta: 0.02, longitudeDelta: 0.02)
    let point: PhotoPoint
    let destination: URL
    @Environment(\.photoPlaceNames) private var names
    @Environment(\.showsMapTiles) private var showsTiles
    @State private var place = PhotoPlace()

    private var title: String {
        place.name(of: point) ?? point.title
    }

    var body: some View {
        Link(destination: destination) {
            VStack(alignment: .leading, spacing: 0) {
                map
                    .frame(height: 160)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
                HStack {
                    Text(title).multilineTextAlignment(.leading)
                    Spacer()
                    Image(systemName: "arrow.up.right").font(.footnote.bold()).foregroundStyle(.tertiary)
                }
                .font(.subheadline)
                .padding(.horizontal, 16).padding(.vertical, 12)
            }
            .contentShape(.rect)
        }
        .foregroundStyle(.primary)
        .listRowInsets(EdgeInsets())
        .accessibilityLabel("撮影場所をマップで開く")
        .accessibilityValue(title)
        .accessibilityIdentifier("photoInfoMap")
        .task(id: point) { await place.look(at: point, in: names ?? .shared) }
    }

    @ViewBuilder private var map: some View {
        if showsTiles {
            Map(
                initialPosition: .region(MKCoordinateRegion(center: point.coordinate, span: Self.span)),
                interactionModes: []
            ) {
                Marker("撮影場所", coordinate: point.coordinate)
            }
            .id(point)
        } else {
            PhotoPlaceholder()
        }
    }
}
