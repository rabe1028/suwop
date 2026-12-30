import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class TransferChoiceTests: XCTestCase {
    func testAPhotoInOnePlaceNamesOnlyItsDestination() async throws {
        let model = try await model()
        XCTAssertEqual(model.transferChoices(for: photo([apple])).map(\.title), [
            "Immich にコピー", "Amazon Photos にコピー",
        ])
    }

    func testAPhotoInSeveralPlacesNamesTheOneItLeaves() async throws {
        let model = try await model()
        let choices = model.transferChoices(for: photo([apple, immich]))
        XCTAssertEqual(choices.map(\.title), [
            "Apple Photos から Immich にコピー",
            "Apple Photos から Amazon Photos にコピー",
            "Immich から Amazon Photos にコピー",
        ])
        XCTAssertEqual(choices.map(\.keys), [[apple], [apple], [immich]])
        XCTAssertEqual(Set(choices.map(\.id)).count, choices.count)
    }

    private let apple = DatedLibrary.key(0)
    private let immich = AssetKey(provider: .immich, scope: "server", assetID: "copy")

    private func photo(_ keys: [AssetKey]) -> UnifiedPhoto {
        UnifiedPhoto(
            assets: keys.map { StoredAsset(key: $0, name: "photo.jpg", revision: "1") },
            presence: keys.count > 1 ? .both : .appleOnly
        )
    }

    private func model() async throws -> LibraryModel {
        let model = try await DatedLibrary([0]).model
        model.transferTargets = [immich, AssetKey(provider: .amazon, scope: "account", assetID: "")].map { key in
            TransferTarget(
                acceptsMove: true,
                connection: GalleryDestinationKey(provider: key.provider, scope: key.scope),
                provider: key.provider,
                scopedTransfer: true
            )
        }
        return model
    }
}
