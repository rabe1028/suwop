import CoreLocation
import Photos
import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class AppleMetadataChangeTests: XCTestCase {
    func testEachChangeWritesOnlyItsOwnProperty() throws {
        let date = Date(timeIntervalSince1970: 1000)
        let place = Coordinates(latitude: 35, longitude: 139)
        let changes: [(MetadataChange, [String])] = [
            (MetadataChange(action: .setCapturedAt, capturedAt: date), ["date 1000.0"]),
            (MetadataChange(action: .setLocation, location: place), ["location 35.0"]),
            (MetadataChange(action: .removeLocation), ["location nil"]),
            (MetadataChange(action: .setRating, rating: 4), ["rating 4"]),
            (MetadataChange(action: .setRating, rating: 0), ["rating 0"]),
            (MetadataChange(action: .setCaption, caption: ""), ["caption \"\""]),
            (
                MetadataChange(action: .editKeywords, addedKeywords: ["海", "空"], removedKeywords: ["山"]),
                ["remove 山", "add 海", "add 空"]
            ),
        ]
        for (change, expected) in changes {
            let recorder = ChangeRecorder()
            try ApplePhotosStore.validateMetadataChange(change)
            try ApplePhotosStore.applyMetadata(change, to: recorder)
            XCTAssertEqual(recorder.writes, expected)
        }
    }

    func testAnIncompleteChangeIsRefusedBeforeAndDuringTheTransaction() {
        for change in [
            MetadataChange(action: .setCapturedAt), MetadataChange(action: .setLocation),
            MetadataChange(action: .setRating), MetadataChange(action: .setRating, rating: 6),
            MetadataChange(action: .setRating, rating: -1),
        ] {
            let recorder = ChangeRecorder()
            XCTAssertThrowsError(try ApplePhotosStore.validateMetadataChange(change))
            XCTAssertThrowsError(try ApplePhotosStore.applyMetadata(change, to: recorder))
            XCTAssertEqual(recorder.writes, [])
        }
        XCTAssertThrowsError(try ApplePhotosStore.validateMetadataChange(MetadataChange(action: .setCaption)))
        XCTAssertThrowsError(try ApplePhotosStore.validateMetadataChange(
            MetadataChange(action: .editKeywords, addedKeywords: [""])
        ))
    }
}

private final class ChangeRecorder: AppleAssetChanges {
    private(set) var writes: [String] = []

    var creationDate: Date? {
        didSet { writes.append("date \(creationDate?.timeIntervalSince1970.description ?? "nil")") }
    }

    var location: CLLocation? {
        didSet { writes.append("location \(location?.coordinate.latitude.description ?? "nil")") }
    }

    var rating = PHAsset.Rating.unset {
        didSet { writes.append("rating \(rating.rawValue)") }
    }

    var caption: String? {
        didSet { writes.append("caption \(caption?.debugDescription ?? "nil")") }
    }

    func addKeyword(_ keyword: String) {
        writes.append("add \(keyword)")
    }

    func removeKeyword(_ keyword: String) {
        writes.append("remove \(keyword)")
    }
}
