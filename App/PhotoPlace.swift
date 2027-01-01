import Foundation
import MapKit
import SuwopShell

struct PhotoPoint: Hashable {
    let latitude: Double
    let longitude: Double

    init?(latitude: Double?, longitude: Double?) {
        guard let latitude, let longitude,
              (-90 ... 90).contains(latitude), (-180 ... 180).contains(longitude) else { return nil }
        self.latitude = latitude
        self.longitude = longitude
    }

    init?(_ asset: StoredAsset) {
        self.init(latitude: asset.latitude, longitude: asset.longitude)
    }

    var coordinate: CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: latitude, longitude: longitude)
    }

    var title: String {
        "\(latitude), \(longitude)"
    }

    var appleMaps: URL? {
        var link = URLComponents(string: "https://maps.apple.com/")
        link?.queryItems = [
            URLQueryItem(name: "ll", value: "\(latitude),\(longitude)"),
            URLQueryItem(name: "q", value: "撮影場所"),
        ]
        return link?.url
    }
}

/// Names stay in memory only, since a list of places tells where the photos were taken.
@MainActor final class PhotoPlaceNames {
    typealias Find = @MainActor (PhotoPoint) async throws -> String?

    private struct Area: Hashable {
        private static let perDegree = 1000.0
        let latitude: Int
        let longitude: Int

        init(_ point: PhotoPoint) {
            latitude = Int((point.latitude * Self.perDegree).rounded())
            longitude = Int((point.longitude * Self.perDegree).rounded())
        }
    }

    static let shared = PhotoPlaceNames { try await PlaceNameRequest($0)?.name() }
    private let limit: Int
    private let find: Find
    private var names: [Area: String] = [:]
    private var order: [Area] = []

    init(limit: Int = 100, find: @escaping Find) {
        self.limit = limit
        self.find = find
    }

    func name(near point: PhotoPoint) async -> String? {
        let area = Area(point)
        if let name = names[area] {
            return name
        }
        guard let name = try? await find(point), !Task.isCancelled else { return nil }
        remember(name, for: area)
        return name
    }

    private func remember(_ name: String, for area: Area) {
        if names.updateValue(name, forKey: area) == nil {
            order.append(area)
        }
        if order.count > limit {
            names[order.removeFirst()] = nil
        }
    }
}

@Observable @MainActor final class PhotoPlace {
    private var found: (point: PhotoPoint, name: String)?

    func name(of point: PhotoPoint) -> String? {
        found?.point == point ? found?.name : nil
    }

    func look(at point: PhotoPoint, in names: PhotoPlaceNames) async {
        let name = await names.name(near: point)
        if !Task.isCancelled {
            found = name.map { (point, $0) }
        }
    }
}

@MainActor private final class PlaceNameRequest {
    private let request: MKReverseGeocodingRequest

    init?(_ point: PhotoPoint) {
        let location = CLLocation(latitude: point.latitude, longitude: point.longitude)
        guard let request = MKReverseGeocodingRequest(location: location) else { return nil }
        self.request = request
    }

    func name() async throws -> String? {
        try await withTaskCancellationHandler {
            try Task.checkCancellation()
            let place = try await request.mapItems.first
            return place?.addressRepresentations?.cityWithContext ?? place?.address?.shortAddress ?? place?.name
        } onCancel: {
            Task { @MainActor in self.request.cancel() }
        }
    }
}
