import CoreLocation
import Foundation
import Photos
import SuwopShell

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
        }
    }

    nonisolated static func applyMetadata(_ change: MetadataChange, to assets: [PHAsset]) throws {
        switch change.action {
        case .setCapturedAt:
            guard let date = change.capturedAt else { throw SuwopError("変更する日時がありません。") }
            for asset in assets {
                PHAssetChangeRequest(for: asset).creationDate = date
            }
        case .setLocation:
            guard let point = change.location else { throw SuwopError("変更する位置情報がありません。") }
            let location = CLLocation(latitude: point.latitude, longitude: point.longitude)
            for asset in assets {
                PHAssetChangeRequest(for: asset).location = location
            }
        case .removeLocation:
            for asset in assets {
                PHAssetChangeRequest(for: asset).location = nil
            }
        }
    }
}
