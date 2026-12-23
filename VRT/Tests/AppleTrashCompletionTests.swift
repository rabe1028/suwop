import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor private final class TrashCompletionEffects {
    enum Outcome: Equatable { case applied, rejected, lost }
    let outcome: Outcome
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "completion", assetID: "fixture"),
        name: "fixture.JPG",
        revision: "1",
        resources: [
            PhotoResource(
                id: "original",
                name: "fixture.JPG",
                role: .image,
                sha1: String(repeating: "1", count: 40),
                bytes: 12
            ),
        ],
        inventoryComplete: true
    )
    private(set) var scans = 0
    private(set) var writes = 0
    private(set) var favoriteWrites = 0
    var visibleAgain = false
    private(set) var order: [String] = []
    private(set) var errorDuringRefresh: String?
    weak var model: LibraryModel?

    init(_ outcome: Outcome) {
        self.outcome = outcome
    }

    private func scan(_ data: JSONValue) throws -> JSONValue {
        XCTAssertEqual(try data["limit"].decode(Int.self), 256)
        scans += 1
        if writes > 0 {
            order.append("refresh")
            errorDuringRefresh = model?.errorMessage
        }
        return try .from(LibrarySnapshot(
            provider: .apple,
            scope: "completion",
            assets: writes == 0 || outcome == .rejected || visibleAgain ? [asset] : [],
            access: .full
        ))
    }

    private func apply() throws -> JSONValue {
        writes += 1
        order.append("delete")
        if outcome == .lost {
            throw NSError(
                domain: "PHPhotosErrorDomain",
                code: 3300,
                userInfo: [NSLocalizedDescriptionKey: "lost native response for \(asset.name)"]
            )
        }
        return try .from(AppleTrashResult(
            applied: outcome == .applied,
            error: outcome == .rejected ? "native rejected" : nil
        ))
    }

    private func write(_ type: String) throws -> JSONValue {
        if type == "appleFavorite" {
            favoriteWrites += 1
            return try .from([asset])
        }
        return try apply()
    }

    func execute(_ operation: ShellOperation) throws -> JSONValue {
        let data = operation.data ?? .null
        switch operation.type {
        case "appleScanOpen": return try scan(data)
        case "appleTrashInspect": return try .from(AppleTrashInspection(
                assets: [
                    AppleFacts(
                        asset: asset,
                        burst: false,
                        canDelete: true,
                        fullAccess: true,
                        live: false,
                        shared: false
                    ),
                ],
                fullAccess: true,
                scope: "completion"
            ))
        case "confirmAppleTrash": return .bool(true)
        case "workspace": return .string("/tmp/trash-completion")
        case "cleanup": return .null
        case "appleExport": return try .from(TransferBundle(assets: [asset], files: [
                TransferFile(
                    resource: asset.resources[0],
                    path: "/tmp/trash-completion/trash-originals/fixture.JPG",
                    signature: FileSignature(bytes: 12, sha256: String(repeating: "2", count: 64))
                ),
            ]))
        case "appleTrashApply", "appleFavorite": return try write(operation.type)
        default: throw SuwopError("Unexpected effect: \(operation.type)")
        }
    }
}

final class AppleTrashCompletionTests: XCTestCase {
    @MainActor func testOnlyUnrelatedVerifiedChangesCanPassAppleTrashSubmission() throws {
        let epoch = ContentPresentationEpoch(independentProviders: [.apple])
        let gate = NativeSubmissionGate()
        let target = AssetKey(provider: .apple, scope: "completion", assetID: "target")
        let other = AssetKey(provider: .apple, scope: "completion", assetID: "other")
        let context = epoch.beginWorkflow()
        func submit(_ keys: [AssetKey]) throws {
            _ = try NativeMutationSubmission.permit(context: context, owner: epoch, gate: gate, appleTrashKeys: keys)
        }
        epoch.invalidateApple([other])
        try submit([target])
        XCTAssertThrowsError(try submit([target, other]))
        XCTAssertThrowsError(try submit([]))
        XCTAssertThrowsError(try NativeMutationSubmission.permit(context: context, owner: epoch, gate: gate))
        epoch.retireApple()
        XCTAssertThrowsError(try submit([target]))
        let refreshed = epoch.beginWorkflow()
        epoch.invalidate()
        XCTAssertThrowsError(try refreshed.requireAppleTrashCurrent([target]))
        let unlocked = epoch.beginWorkflow()
        epoch.invalidateProtection()
        XCTAssertThrowsError(try unlocked.requireAppleTrashCurrent([target]))
    }

    @MainActor func testDeletionCompletionQueuesRefreshAfterBusyClearsAndKeepsKnownFailureAndUnknownFence(
    ) async throws {
        for outcome in [TrashCompletionEffects.Outcome.applied, .rejected, .lost] {
            let effects = TrashCompletionEffects(outcome)
            let runtime = try RustRuntime(root: FixtureCatalog.directory())
            let model = LibraryModel(runtime: runtime) { try effects.execute($0) }
            effects.model = model
            model.send(["type": .string("initialize"), "scope": .string("completion")])
            try await waitUntil { !model.isBusy && !model.status.isEmpty }
            model.refresh()
            try await waitUntil { effects.scans == 1 && !model.isBusy }
            let photo = try await model.loadFixturePhoto()
            model.trashOnApple([photo])
            try await waitUntil { effects.scans == 2 && !model.isBusy }
            XCTAssertEqual(effects.order, ["delete", "refresh"])
            XCTAssertEqual(effects.writes, 1)
            await model.gallery?.reload()
            XCTAssertEqual(model.gallery?.layout?.total, outcome == .rejected ? 1 : 0)
            let summary = try await runtime.query.librarySummary()
            XCTAssertEqual(summary.appleAccess, .full)
            let permitted = try await model.ordinaryAccess(effects.asset.key)
            XCTAssertEqual(permitted, outcome == .rejected)
            await model.readHistory(.appleTrash)
            if outcome == .applied {
                XCTAssertNil(model.errorMessage)
            } else {
                // PhotoKit's description names the file, which the public catalog no longer shows.
                let diagnostic = outcome == .rejected ? "native rejected" : "処理を完了できませんでした（PHPhotosErrorDomain 3300）。"
                XCTAssertEqual(effects.errorDuringRefresh, diagnostic)
                XCTAssertEqual(model.errorMessage, diagnostic)
                XCTAssertTrue(model.showAppleTrash)
            }
            XCTAssertEqual(model.pendingAppleTrashOperations.count, outcome == .lost ? 1 : 0)
            print("TRASH_COMPLETION_PASS \(outcome)")
            if outcome == .lost {
                try await verifyUnknownFence(effects, model: model, runtime: runtime)
            }
        }
    }

    @MainActor private func verifyUnknownFence(
        _ effects: TrashCompletionEffects, model: LibraryModel, runtime _: RustRuntime
    ) async throws {
        await model.readHistory(.appleTrash)
        let pending = try XCTUnwrap(model.pendingAppleTrashOperations.first)
        XCTAssertEqual(pending.outcome, .unknown)
        let favorite: [String: JSONValue] = try [
            "type": .string("setFavorite"), "keys": .from([effects.asset.key]), "value": .bool(false),
            "expectedApple": .from([
                AppleFavoriteWitness(
                    isFavorite: effects.asset.isFavorite, key: effects.asset.key, revision: effects.asset.revision
                ),
            ]),
        ]
        model.send(favorite)
        try await waitUntil { !model.isBusy && model.errorMessage?.contains("可視性を確認") == true }
        XCTAssertEqual(model.gallery?.layout?.total, 0)
        XCTAssertEqual(effects.favoriteWrites, 0)

        // A fresh visible scan permits content access, but cannot resolve a lost delete callback.
        effects.visibleAgain = true
        model.refresh()
        try await waitUntil { effects.scans == 3 && !model.isBusy }
        await model.gallery?.reload()
        XCTAssertEqual(model.gallery?.layout?.total, 1)
        await model.readHistory(.appleTrash)
        XCTAssertEqual(model.pendingAppleTrashOperations.count, 1)
        XCTAssertEqual(model.pendingAppleTrashOperations.first?.id, pending.id)
        XCTAssertEqual(model.pendingAppleTrashOperations.first?.outcome, .unknown)
        model.send(favorite)
        try await waitUntil { !model.isBusy && model.errorMessage?.contains("削除結果が不明") == true }
        XCTAssertEqual(effects.writes, 1)
        XCTAssertEqual(effects.favoriteWrites, 0)
        await model.readHistory(.appleTrash)
        XCTAssertEqual(model.pendingAppleTrashOperations.count, 1)
        XCTAssertEqual(model.pendingAppleTrashOperations.first?.id, pending.id)
        XCTAssertEqual(model.pendingAppleTrashOperations.first?.outcome, .unknown)
        print("TRASH_UNKNOWN_FENCE_PASS visible_reappearance")
    }

    @MainActor private func waitUntil(_ condition: @MainActor () -> Bool) async throws {
        for _ in 0 ..< 200 {
            if condition() {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("LibraryModel did not complete its operation and deferred refresh.")
    }
}
