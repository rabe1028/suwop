import SuwopShell
@testable import SuwopVRTHost
import UIKit
import XCTest

@MainActor enum SnapshotFixtures {
    static func editor(adjusted: Bool = false) async throws -> ImageEditorModel {
        let source = FileManager.default.temporaryDirectory.appendingPathComponent("editor-\(UUID().uuidString).png")
        try XCTUnwrap(image(index: 0).pngData()).write(to: source)
        let size = PixelSize(height: 360, width: 360)
        let initial = ImageTransform(
            clockwiseQuarterTurns: 0,
            color: ColorAdjustments(brightness: 0, contrast: 0, exposure: 0, filter: .original, saturation: 0),
            crop: PixelCrop(height: 360, width: 360, x: 0, y: 0),
            flipHorizontal: false
        )
        let model = try ImageEditorModel(ImageEditPresentation(
            base: .original,
            draft: ImageEditDraft(cursor: 0, dimensions: size, history: [initial], initial: initial),
            name: "夏の写真.JPG",
            orientation: 1,
            outputFormat: .jpeg,
            path: source.path
        ))
        if adjusted {
            model.apply(.setColor, color: ColorAdjustments(
                brightness: 10, contrast: 15, exposure: -50, filter: .sepia, saturation: -25
            ))
        } else {
            model.render()
        }
        for _ in 0 ..< 200 {
            if !model.isRendering {
                break
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        XCTAssertTrue(model.previewReady, model.error ?? "Editor preview did not complete")
        _ = try XCTUnwrap(model.image)
        return model
    }

    static func closeEditor(_ model: ImageEditorModel) async throws {
        await model.stop()
        try FileManager.default.removeItem(atPath: model.presentation.path)
    }

    static func model(
        populated: Bool = true,
        selectedPhotoIDs: [String] = [],
        editClipboard: EditClipboard? = nil,
        pendingEditPastes: [PendingEditPaste] = []
    ) throws -> LibraryModel {
        try SnapshotLibraryFixture.model(
            populated: populated,
            selectedPhotoIDs: selectedPhotoIDs,
            editClipboard: editClipboard,
            pendingEditPastes: pendingEditPastes
        )
    }

    static func trashModel(pending: Bool) throws -> LibraryModel {
        let key = AssetKey(provider: .immich, scope: "remote", assetID: "11111111-1111-4111-8111-111111111111")
        let identity = TrashIdentity(
            checksum: String(repeating: "1", count: 40),
            createdAt: "2025-07-01T00:00:00Z",
            key: key,
            mediaType: "IMAGE",
            modifiedAt: "2025-07-01T00:00:00Z",
            name: "夏の思い出.JPG"
        )
        let photo = StoredAsset(
            appleVisibility: .visible,
            key: key,
            name: identity.name,
            capturedAt: Date(timeIntervalSince1970: 1_751_328_000),
            revision: "1"
        )
        let operation = TrashOperation(
            action: .trash,
            assets: [identity],
            id: "33333333-3333-4333-8333-333333333333",
            scope: "remote"
        )
        let state = SavedLibrary(
            appleScope: "vrt",
            pendingTrash: pending ? [operation] : [],
            schemaVersion: 11,
            trash: TrashSnapshot(items: [TrashItem(asset: photo, identity: identity)], scope: "remote", verified: true)
        )
        let bridge = try CoreBridge()
        let read = try XCTUnwrap(bridge.call(0, input: .object([
            "type": .string("initialize"), "scope": .string("vrt"),
        ])).decode([EffectRequest].self).first)
        let persist = try XCTUnwrap(SnapshotLibraryFixture.resolve(bridge, request: read, value: .from(state)).first)
        XCTAssertTrue(try SnapshotLibraryFixture.resolve(bridge, request: persist, value: .null).isEmpty)
        let view = try bridge.call(2).decode(ViewModel.self)
        XCTAssertFalse(try XCTUnwrap(view.state.trash).verified)
        return LibraryModel(snapshotView: view, images: [:])
    }

    static func appleTrashModel() throws -> LibraryModel {
        let operation = AppleTrashOperation(
            assets: [SnapshotLibraryFixture.assets()[0]],
            id: "33333333-3333-4333-8333-333333333333",
            outcome: .unknown,
            scope: "vrt",
            visibility: .absent
        )
        let state = SavedLibrary(appleScope: "vrt", pendingAppleTrash: [operation], schemaVersion: 11)
        let bridge = try CoreBridge()
        let read = try XCTUnwrap(bridge
            .call(0, input: .object(["type": .string("initialize"), "scope": .string("vrt")]))
            .decode([EffectRequest].self).first)
        let persist = try XCTUnwrap(SnapshotLibraryFixture.resolve(bridge, request: read, value: .from(state)).first)
        XCTAssertTrue(try SnapshotLibraryFixture.resolve(bridge, request: persist, value: .null).isEmpty)
        return try LibraryModel(snapshotView: bridge.call(2).decode(ViewModel.self), images: [:])
    }

    static func image(index: Int) -> UIImage {
        SnapshotLibraryFixture.image(index: index)
    }
}
