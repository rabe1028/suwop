import Photos
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class AppleMediaTraitsTests: XCTestCase {
    func testEverySubtypeOfPhotoKitNamesItsKind() {
        let expected: [(PHAssetMediaSubtype, MediaKind)] = [
            (.photoScreenshot, .screenshots), (.photoPanorama, .panoramas), (.photoDepthEffect, .portraits),
            (.photoHDR, .hdr), (.photoAnimation, .animated), (.spatialMedia, .spatial),
            (.videoHighFrameRate, .slowMotion), (.videoTimelapse, .timeLapse),
            (.videoScreenRecording, .screenRecordings), (.videoCinematic, .cinematic),
        ]
        for (subtype, kind) in expected {
            XCTAssertEqual(AppleMediaTraits(subtypes: subtype).kinds, [kind])
        }
        XCTAssertEqual(AppleMediaTraits(subtypes: [.photoHDR, .photoDepthEffect]).kinds, [.portraits, .hdr])
    }

    func testAPlainLivePhotoHasNoKindOfItsOwn() {
        XCTAssertEqual(AppleMediaTraits(subtypes: .photoLive, playbackStyle: .livePhoto).kinds, [])
    }

    func testEffectsOfALivePhotoComeFromItsPlayback() {
        XCTAssertEqual(AppleMediaTraits(variation: .longExposure).kinds, [.longExposure])
        XCTAssertEqual(AppleMediaTraits(variation: .autoloop).kinds, [.looping])
        XCTAssertEqual(AppleMediaTraits(variation: .mirror).kinds, [.looping])
        XCTAssertEqual(AppleMediaTraits(playbackStyle: .videoLooping, variation: .autoloop).kinds, [.looping])
        XCTAssertEqual(AppleMediaTraits(belongsToBurst: true).kinds, [.bursts])
    }

    func testOnlyMembersOfTheSelfiesAlbumBecomeSelfies() {
        let marked = [facts("front"), facts("back"), facts("unread", metadata: nil)]
            .marking(selfies: ["front", "unread"])
        XCTAssertEqual(marked.map(\.metadata?.kinds), [[.hdr, .selfies], [.hdr], nil])
    }

    private func facts(_ id: String, metadata: AssetMetadata? = AssetMetadata(kinds: [.hdr])) -> AppleFacts {
        AppleFacts(
            asset: StoredAsset(
                key: AssetKey(provider: .apple, scope: "library", assetID: id),
                name: id,
                revision: "1",
                resources: [],
                isFavorite: false,
                inventoryComplete: true,
                deletionBlockers: []
            ),
            burst: false,
            canDelete: true,
            fullAccess: true,
            live: false,
            metadata: metadata,
            shared: false
        )
    }
}
