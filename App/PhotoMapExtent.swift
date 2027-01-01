import MapKit
import SuwopShell

/// Narrows the world down to the part that has photos, because a group tells only its center.
@MainActor struct PhotoMapExtent {
    typealias Read = @MainActor (MKCoordinateRegion) async throws -> [CLLocationCoordinate2D]

    static let across = 16
    static let narrowest = 0.02
    static let world = MKCoordinateRegion(
        center: CLLocationCoordinate2D(latitude: 0, longitude: 0),
        span: MKCoordinateSpan(latitudeDelta: 180, longitudeDelta: 360)
    )

    let read: Read

    func find() async throws -> MKCoordinateRegion? {
        var region = Self.world
        for _ in 0 ..< 10 {
            guard let next = try await Self.around(read(region), within: region) else { return nil }
            let isSettled = next.span.longitudeDelta > region.span.longitudeDelta * 0.7
                && next.span.latitudeDelta > region.span.latitudeDelta * 0.7
            region = next
            if isSettled || max(next.span.longitudeDelta, next.span.latitudeDelta) <= Self.narrowest {
                break
            }
        }
        return region
    }

    static func around(
        _ centers: [CLLocationCoordinate2D], within region: MKCoordinateRegion
    ) -> MKCoordinateRegion? {
        guard let south = centers.map(\.latitude).min(), let north = centers.map(\.latitude).max(),
              let west = centers.map(\.longitude).min(), let east = centers.map(\.longitude).max()
        else { return nil }
        let cell = max(region.span.latitudeDelta, region.span.longitudeDelta) / Double(across / 2)
        return MKCoordinateRegion(
            center: CLLocationCoordinate2D(latitude: (south + north) / 2, longitude: (west + east) / 2),
            span: MKCoordinateSpan(
                latitudeDelta: min(max(north - south + cell * 2, narrowest), 180),
                longitudeDelta: min(max(east - west + cell * 2, narrowest), 360)
            )
        )
    }
}
