#if canImport(MapKit)
    import Foundation
    import MapKit

    public extension PlaceNameLookup {
        /// Fixed to Japanese so that stored names stay searchable when the device language changes.
        static func apple(locale: Locale = Locale(identifier: "ja_JP")) -> PlaceNameLookup {
            PlaceNameLookup { cell in
                do {
                    return try await ApplePlaceRequest(cell, locale: locale)?.name()
                } catch let error as MKError {
                    switch error.code {
                    case .placemarkNotFound: return nil
                    case .loadingThrottled, .serverFailure: throw Refused()
                    default: throw error
                    }
                }
            }
        }
    }

    @MainActor private final class ApplePlaceRequest {
        private let request: MKReverseGeocodingRequest

        init?(_ cell: PlaceCell, locale: Locale) {
            let location = CLLocation(latitude: cell.latitude, longitude: cell.longitude)
            guard let request = MKReverseGeocodingRequest(location: location) else { return nil }
            request.preferredLocale = locale
            self.request = request
        }

        func name() async throws -> MapPlace? {
            try await withTaskCancellationHandler {
                try Task.checkCancellation()
                return try await request.mapItems.first?.addressRepresentations
                    .map { MapPlace(ApplePlaceText($0)) }
                    .flatMap { $0.isEmpty ? nil : $0 }
            } onCancel: {
                Task { @MainActor in self.request.cancel() }
            }
        }
    }

    private extension ApplePlaceText {
        init(_ address: MKAddressRepresentations) {
            self.init(
                countryCode: address.region?.identifier,
                country: address.regionName,
                city: address.cityName,
                cityInContext: address.cityWithContext(.short) ?? address.cityWithContext,
                addressLines: address.fullAddress(includingRegion: false, singleLine: false)?
                    .components(separatedBy: .newlines) ?? []
            )
        }
    }
#endif
