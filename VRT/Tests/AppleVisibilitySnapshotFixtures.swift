import SuwopShell
@testable import SuwopVRTHost
import XCTest

extension SnapshotFixtures {
    @MainActor static func appleVisibilityModel(observed: Bool = false) async throws -> LibraryModel {
        let target = VisibilityTarget(
            key: AssetKey(provider: .apple, scope: "vrt", assetID: "private-target"),
            observation: observed ? .observedHidden : nil,
            witnessDigest: String(repeating: "1", count: 64)
        )
        let operation = AppleVisibilityOperation(
            action: .hide,
            id: "44444444-4444-4444-8444-444444444444",
            outcome: .unknown,
            scope: "vrt",
            targets: [target]
        )
        let model = try seeded { catalog in
            try catalog.insert(operation, id: operation.id, family: 8)
            try catalog.fence(target.key, kind: 3, owner: "j8:" + operation.id)
        }
        await model.readHistory(.appleVisibility)
        XCTAssertEqual(model.appleVisibilityOperations.first?.canUnhide, observed)
        return model
    }
}
