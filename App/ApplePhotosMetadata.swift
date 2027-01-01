import CoreLocation
import Foundation
import Photos
import SuwopShell

/// The properties of one photo that a metadata change may write.
protocol AppleAssetChanges: AnyObject {
    var creationDate: Date? { get set }
    var location: CLLocation? { get set }
    var rating: PHAsset.Rating { get set }
    var caption: String? { get set }
    func addKeyword(_ keyword: String)
    func removeKeyword(_ keyword: String)
}

extension PHAssetChangeRequest: AppleAssetChanges {}

extension ApplePhotosStore {
    nonisolated static func validateMetadataChange(_ change: MetadataChange) throws {
        switch change.action {
        case .setCapturedAt:
            guard let date = change.capturedAt, date.timeIntervalSince1970.isFinite else {
                throw SuwopError("変更する日時が不正です。")
            }
        case .setLocation:
            guard let point = change.location, point.latitude.isFinite, point.longitude.isFinite,
                  (-90 ... 90).contains(point.latitude), (-180 ... 180).contains(point.longitude)
            else { throw SuwopError("変更する座標が不正です。") }
        case .removeLocation: break
        case .setRating:
            _ = try nativeRating(change.rating)
        case .editKeywords:
            guard !(change.addedKeywords + change.removedKeywords).contains(where: \.isEmpty) else {
                throw SuwopError("変更するキーワードが不正です。")
            }
        case .setCaption:
            guard change.caption != nil else { throw SuwopError("変更するキャプションがありません。") }
        }
    }

    nonisolated static func applyMetadata(_ change: MetadataChange, to request: some AppleAssetChanges) throws {
        switch change.action {
        case .setCapturedAt:
            guard let date = change.capturedAt else { throw SuwopError("変更する日時がありません。") }
            request.creationDate = date
        case .setLocation:
            guard let point = change.location else { throw SuwopError("変更する位置情報がありません。") }
            request.location = CLLocation(latitude: point.latitude, longitude: point.longitude)
        case .removeLocation:
            request.location = nil
        case .setRating:
            request.rating = try nativeRating(change.rating)
        case .editKeywords:
            change.removedKeywords.forEach(request.removeKeyword)
            change.addedKeywords.forEach(request.addKeyword)
        case .setCaption:
            request.caption = change.caption
        }
    }

    private nonisolated static func nativeRating(_ stars: Int64?) throws -> PHAsset.Rating {
        guard let stars, (0 ... 5).contains(stars), let rating = PHAsset.Rating(rawValue: Int(stars)) else {
            throw SuwopError("変更する評価が不正です。")
        }
        return rating
    }
}
