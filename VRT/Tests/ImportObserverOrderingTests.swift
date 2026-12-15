import Foundation
import SuwopShell
@testable import SuwopVRTHost
import XCTest

/// Real LibraryModel observer, Core effects and SQLite; generated native bytes.
@MainActor private final class ObserverImportFixture {
    let root: URL
    let runtime: RustRuntime
    let shell: AppleShell
    var model: LibraryModel?
    var submissions = 0
    var readbacks = 0
    var scans = 0
    var releases = 0
    var importPhaseAtRelease: ImportPhase?
    var holdSubmission = false
    var holdRelease = false
    var submitted: CheckedContinuation<Void, Never>?
    var releasing: CheckedContinuation<Void, Never>?
    var retired: ContentPresentationContext?
    let key = AssetKey(provider: .apple, scope: "observer-generated", assetID: "created-generated")
    let entryID = UUID().uuidString
    let stagedID = UUID().uuidString
    let protectedAsset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "observer-generated", assetID: "protected-generated"),
        name: "protected.png",
        revision: "protected-revision",
        inventoryComplete: true
    )

    init(root: URL? = nil) throws {
        let root = root ?? FileManager.default.temporaryDirectory.appendingPathComponent("import-observer-\(UUID())")
        self.root = root
        runtime = try RustRuntime(root: root)
        shell = try AppleShell(root: root)
    }

    func start(reopening: Bool = false) async throws -> LibraryModel {
        if !reopening {
            _ = try FixtureCatalog(
                root: root,
                appleScope: key.scope,
                protectedEntries: [FixtureProtection(id: entryID, key: protectedAsset.key)]
            )
        }
        let model = LibraryModel(runtime: runtime, shell: shell) { [weak self] operation, context in
            guard let self else { throw CancellationError() }
            return try await execute(operation, context: context)
        }
        self.model = model
        try await sendCore([
            "type": .string("initialize"), "scope": .string(key.scope),
        ])
        model.refresh()
        return model
    }

    func seedProtectedImage() async throws {
        let sceneID = JSONValue.string(UUID().uuidString)
        let grantID = JSONValue.string(UUID().uuidString)
        try await sendCore([
            "type": .string("sceneChanged"),
            "subsystem": .string("protected"),
            "sceneID": sceneID,
            "phase": .string("active"),
        ])
        try await sendCore([
            "type": .string("beginProtectedAccess"), "sceneID": sceneID, "challengeID": grantID,
            "purpose": .string("view"),
        ])
        try await sendCore([
            "type": .string("requestProtectedImage"), "entryID": .string(entryID),
            "requestID": .string(UUID().uuidString), "grantID": grantID, "kind": .string("preview"),
        ])
        let snapshot = try await runtime.snapshot()
        XCTAssertEqual(snapshot.view.protectedView.image?.stagedID, stagedID)
        model?.publish(snapshot)
        await model?.refreshReads?.value
    }

    private func sendCore(_ event: [String: JSONValue]) async throws {
        let requests = try await runtime.update(.object(event))
        try await EffectBatch.drain(
            requests,
            context: shell.beginWorkflow(),
            execute: { [weak self] operation, context in
                guard let self, let context else { throw CancellationError() }
                return try await execute(operation, context: context)
            },
            resolve: { [runtime] reply in
                try await runtime.resolve(id: reply.id, value: reply.value, error: reply.failure)
            }
        )
    }

    private func execute(_ operation: ShellOperation, context: ContentPresentationContext) async throws -> JSONValue {
        switch operation.type {
        case "appleScanOpen":
            scans += 1
            return try .from(LibrarySnapshot(
                provider: .apple,
                scope: key.scope,
                assets: [protectedAsset],
                access: .full
            ))
        case "authenticateProtected":
            let challenge = try (operation.data ?? .null)["challenge"].decode(ProtectedChallenge.self)
            return try .from(ProtectedAuthResult(
                challengeID: challenge.challengeID,
                outcome: .success,
                sceneID: challenge.sceneID,
                scope: challenge.scope
            ))
        case "readStagedImage", "publishStagedImage":
            let data = (operation.data ?? .null)["ticket"]
            XCTAssertEqual(data["authority"]["type"].string, "protected")
            let ticket = try data.decode(StagedImageTicket.self)
            return try .from(StagedImageResult(
                freshAppleAsset: protectedAsset, fullAccess: true, requestID: ticket.requestID, stagedID: stagedID
            ))
        case "releaseStagedImage" where (operation.data ?? .null)["authority"].string == "protected":
            XCTAssertEqual((operation.data ?? .null)["stagedID"].string, stagedID)
            importPhaseAtRelease = try (FixtureCatalog(root: root, appleScope: key.scope).rows(0) as [ImportJournal])
                .first?.phase
            if holdRelease {
                await withCheckedContinuation { releasing = $0 }
            }
            try operation.checkCancellation()
            releases += 1
            return .null
        case "resolveImportResource": return .string("/generated/staged.png")
        case "releaseImportStaging": return .null
        case "appleImportStaged": return try await submitImport(context: context)
        case "appleImportReadback": return try await readback(operation, context: context)
        default: return try await shell.execute(operation, context: context)
        }
    }

    private func submitImport(context: ContentPresentationContext) async throws -> JSONValue {
        try context.requireCurrent()
        submissions += 1
        retired = context
        let model = try XCTUnwrap(model)
        model.photoLibraryChanged(assetsChanged: true)
        // Wait for the real observer's Core event before returning new IDs.
        for _ in 0 ..< 200 {
            if try await runtime.query.librarySummary().appleAccess == .unavailable {
                if holdSubmission {
                    await withCheckedContinuation { submitted = $0 }
                }
                return try .from([key])
            }
            await Task.yield()
        }
        throw SuwopError("Import observer did not invalidate Core")
    }

    private func readback(_ operation: ShellOperation, context: ContentPresentationContext) async throws -> JSONValue {
        readbacks += 1
        XCTAssertFalse(context.permits())
        try context.requireProtectionCurrent()
        let data = operation.data ?? .null
        let keys = try data["keys"].decode([AssetKey].self)
        XCTAssertEqual(keys, [key])
        let disk = try FixtureCatalog(root: root, appleScope: key.scope)
        let record = try XCTUnwrap((disk.rows(0) as [ImportJournal]).first { $0.id == data["item_id"].string })
        XCTAssertEqual(record.phase, .submitting)
        XCTAssertEqual(record.destinationKeys, keys)
        XCTAssertEqual(record.created, true)
        let resource = PhotoResource(
            id: "original",
            name: "photo.png",
            role: .image,
            sha1: String(repeating: "1", count: 40),
            bytes: 4
        )
        let asset = StoredAsset(
            appleVisibility: .visible,
            key: key,
            name: "photo.png",
            revision: "new",
            resources: [resource],
            inventoryComplete: true
        )
        let file = TransferFile(
            resource: resource,
            path: "/generated/photo.png",
            signature: FileSignature(bytes: 4, sha256: String(repeating: "a", count: 64))
        )
        return try .from(TransferBundle(assets: [asset], files: [file]))
    }
}

final class ImportObserverOrderingTests: XCTestCase {
    @MainActor func testObserverCleanupWaitsForSubmittedImportEffects() async throws {
        let fixture = try ObserverImportFixture()
        defer {
            fixture.submitted?.resume()
            try? FileManager.default.removeItem(at: fixture.root)
        }
        let model = try await startWithProtectedImage(fixture)
        fixture.holdSubmission = true
        model.importExternalFiles(operation: UUID().uuidString, destination: .apple, items: [item()])
        try await waitUntil { fixture.submitted != nil }
        try await Task.sleep(for: .milliseconds(100))
        let submitted = try XCTUnwrap(fixture.submitted)
        fixture.submitted = nil
        submitted.resume()
        try await waitUntil { fixture.releases == 1 && model.settled }
        XCTAssertEqual(fixture.importPhaseAtRelease, .verified)
        let disk = try FixtureCatalog(root: fixture.root, appleScope: fixture.key.scope)
        XCTAssertEqual((disk.rows(0) as [ImportJournal]).map(\.phase), [.verified])
    }

    @MainActor func testStopLetsObserverCleanupFinishWithoutStartingAnotherDrain() async throws {
        let fixture = try ObserverImportFixture()
        defer {
            fixture.releasing?.resume()
            try? FileManager.default.removeItem(at: fixture.root)
        }
        let model = try await startWithProtectedImage(fixture)
        let scans = fixture.scans
        fixture.holdRelease = true
        model.photoLibraryChanged(assetsChanged: true)
        try await waitUntil { fixture.releasing != nil }
        model.stop()
        let release = try XCTUnwrap(fixture.releasing)
        fixture.releasing = nil
        release.resume()
        try await waitUntil { fixture.releases == 1 && model.settled }
        XCTAssertEqual(fixture.scans, scans)
    }

    @MainActor func testStoppedObserverDoesNotRescanSharedStoreAfterReopen() async throws {
        let closed = try ObserverImportFixture()
        defer {
            closed.releasing?.resume()
            try? FileManager.default.removeItem(at: closed.root)
        }
        let model = try await startWithProtectedImage(closed)
        let scans = closed.scans
        closed.holdRelease = true
        model.photoLibraryChanged(assetsChanged: true)
        try await waitUntil { closed.releasing != nil }
        model.stop()

        let reopened = try ObserverImportFixture(root: closed.root)
        let newModel = try await reopened.start(reopening: true)
        try await waitUntil { newModel.settled }
        let newContext = reopened.shell.beginWorkflow()
        let release = try XCTUnwrap(closed.releasing)
        closed.releasing = nil
        release.resume()
        try await waitUntil { closed.releases == 1 && model.settled }
        XCTAssertEqual(closed.scans, scans)
        XCTAssertTrue(newContext.permits())
        XCTAssertTrue(newModel.settled)
    }

    @MainActor func testObserverAfterCreationPersistsFirstCompletionAndCancelsRemainingWithoutRenewal() async throws {
        for count in [1, 2] {
            let fixture = try ObserverImportFixture()
            defer { try? FileManager.default.removeItem(at: fixture.root) }
            let model = try await fixture.start()
            try await waitUntil { !model.isBusy }
            let items = (0 ..< count).map { _ in item() }
            model.importExternalFiles(operation: UUID().uuidString, destination: .apple, items: items)
            try await waitUntil { fixture.submissions > 0 && !model.isBusy }
            let disk = try FixtureCatalog(root: fixture.root, appleScope: fixture.key.scope)
            XCTAssertEqual(
                (disk.rows(0) as [ImportJournal]).map(\.phase),
                count == 1 ? [.verified] : [.verified, .cancelled]
            )
            if count == 1 {
                XCTAssertNil(model.errorMessage)
            }
            XCTAssertEqual((disk.rows(0) as [ImportJournal]).first?.destinationKeys, [fixture.key])
            XCTAssertEqual(fixture.submissions, 1)
            XCTAssertEqual(fixture.readbacks, 1)
            XCTAssertThrowsError(try NativeMutationSubmission.permit(
                context: XCTUnwrap(fixture.retired),
                owner: fixture.shell.presentationEpoch,
                gate: fixture.shell.amazonSubmission
            ))
        }
    }

    @MainActor private func startWithProtectedImage(_ fixture: ObserverImportFixture) async throws -> LibraryModel {
        let model = try await fixture.start()
        try await waitUntil { model.settled }
        try await fixture.seedProtectedImage()
        return model
    }

    private func item() -> NativeImportItem {
        let resource = NativeImportResource(
            token: UUID().uuidString,
            name: "photo.png",
            role: "image",
            mediaType: "image/png",
            sha256: String(repeating: "a", count: 64),
            bytes: 4,
            contentIdentifier: nil
        )
        return NativeImportItem(
            id: UUID().uuidString,
            resources: [resource],
            metadata: NativeImportMetadata(capturedAt: nil, latitude: nil, longitude: nil, favorite: false)
        )
    }

    @MainActor private func waitUntil(_ ready: () -> Bool) async throws {
        for _ in 0 ..< 300 {
            if ready() {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("Import observer workflow did not settle")
        throw SuwopError("Import observer timeout")
    }
}
