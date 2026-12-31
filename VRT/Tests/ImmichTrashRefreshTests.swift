import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor private final class ImmichTrashServer {
    enum Outcome { case applied, lost, cancelled }
    enum Listing: Equatable { case library, trash }
    static let deleted = "11111111-1111-4111-8111-111111111111"
    static let kept = "33333333-3333-4333-8333-333333333333"
    static let owner = "22222222-2222-4222-8222-222222222222"
    var outcome = Outcome.applied
    var scope = ""
    private(set) var listings: [Listing] = []
    private(set) var deletions = 0
    private var trashed: Set<String> = []

    var deletedKey: AssetKey {
        AssetKey(provider: .immich, scope: scope, assetID: Self.deleted)
    }

    var keptKey: AssetKey {
        AssetKey(provider: .immich, scope: scope, assetID: Self.kept)
    }

    func forgetListings() {
        listings = []
    }

    func serverFinishesLostDeletion() {
        trashed = [Self.deleted]
    }

    private func asset(_ id: String) -> JSONValue {
        .object([
            "id": .string(id), "ownerId": .string(Self.owner), "type": .string("IMAGE"),
            "originalFileName": .string("remote.jpg"),
            "checksum": .string(String(repeating: String(id.prefix(1)), count: 40)),
            "fileCreatedAt": .string("2025-07-01T00:00:00Z"), "fileModifiedAt": .string("2025-07-01T00:00:00Z"),
            "updatedAt": .string("active"), "visibility": .string("timeline"), "isFavorite": .bool(false),
            "isEdited": .bool(false), "isOffline": .bool(false), "isTrashed": .bool(trashed.contains(id)),
            "libraryId": .null, "exifInfo": .object(["fileSizeInByte": .number(12)]),
        ])
    }

    func execute(_ operation: ShellOperation) throws -> JSONValue {
        let data = operation.data ?? .null
        switch operation.type {
        case "saveCredential", "removeCredential": return .null
        case "appleScanOpen":
            return try .from(LibrarySnapshot(
                provider: .apple, scope: data["scope"].decode(String.self), access: .full
            ))
        case "confirmTrash": return .bool(outcome != .cancelled)
        case "http": return try .from(HttpResponse(body: respond(to: data.decode(HttpRequest.self)), status: 200))
        default: throw SuwopError("Unexpected effect: \(operation.type)")
        }
    }

    private func respond(to request: HttpRequest) throws -> JSONValue {
        if request.method == "DELETE" {
            return try delete(request.body["ids"].decode([String].self))
        }
        if request.url.hasSuffix("/search/metadata") {
            return try list(request)
        }
        if request.url.contains("/asset-files?") {
            return .array([])
        }
        return try account(request.url)
    }

    private func account(_ url: String) throws -> JSONValue {
        let answers: [String: JSONValue] = [
            "/server/version": .object(["major": .number(3), "minor": .number(2), "patch": .number(4)]),
            "/users/me": .object(["id": .string(Self.owner)]),
            "/config": .object(["trash": .object(["enabled": .bool(true), "days": .number(30)])]),
            "/assets/\(Self.deleted)": asset(Self.deleted),
            "/assets/\(Self.kept)": asset(Self.kept),
        ]
        guard let answer = answers.first(where: { url.hasSuffix($0.key) })?.value else {
            throw SuwopError("Unexpected request: \(url)")
        }
        return answer
    }

    private func delete(_ ids: [String]) throws -> JSONValue {
        deletions += 1
        if outcome == .lost {
            throw SuwopError("lost response")
        }
        trashed.formUnion(ids)
        return .null
    }

    private func list(_ request: HttpRequest) throws -> JSONValue {
        let deletion = try request.body["filter"]["trashedAt"].decode([String: JSONValue].self)
        let listing: Listing = deletion.keys.contains("ne") ? .trash : .library
        listings.append(listing)
        let items = [Self.deleted, Self.kept].filter { trashed.contains($0) == (listing == .trash) }.map(asset)
        return .object(["assets": .object(["items": .array(items), "nextCursor": .null])])
    }
}

final class ImmichTrashRefreshTests: XCTestCase {
    @MainActor func testMovingToTheTrashReadsTheLibraryAndTheTrashAgain() async throws {
        let (model, server) = try await connectedLibrary()
        model.changeTrash([server.deletedKey], action: .trash)
        try await settle(model) { Set(server.listings) == [.library, .trash] }
        XCTAssertEqual(server.deletions, 1)
        XCTAssertNil(model.errorMessage)
        XCTAssertEqual(server.listings.count, 2)
        await model.readTrash()
        XCTAssertEqual(model.trashCounts?.verified?.scope, server.scope)
        let permitted = try await model.ordinaryAccess(server.keptKey)
        XCTAssertTrue(permitted)
    }

    @MainActor func testMovingASelectionToTheTrashReadsTheLibraryAgain() async throws {
        let (model, server) = try await connectedLibrary()
        try await model.select(model.fixtureTile(), selected: true)
        try await settle(model) { model.selection.photos == 1 }
        model.applySelection("trashImmich")
        try await settle(model) { server.listings.contains(.library) }
        XCTAssertEqual(server.deletions, 1)
        XCTAssertNil(model.errorMessage)
    }

    @MainActor func testALostDeletionReadsTheLibraryAgainAndKeepsItsError() async throws {
        let (model, server) = try await connectedLibrary()
        server.outcome = .lost
        model.changeTrash([server.deletedKey], action: .trash)
        try await settle(model) { server.listings == [.library] }
        XCTAssertEqual(server.deletions, 1)
        XCTAssertEqual(model.errorMessage, "lost response")
        let permitted = try await model.ordinaryAccess(server.deletedKey)
        XCTAssertTrue(permitted)
        await model.readHistory(.trash)
        let pending = try XCTUnwrap(model.pendingTrashOperations.first)

        server.serverFinishesLostDeletion()
        server.forgetListings()
        model.resolveTrash(pending)
        try await settle(model) { Set(server.listings) == [.library, .trash] }
        XCTAssertEqual(server.deletions, 1)
        XCTAssertNil(model.errorMessage)
    }

    @MainActor func testCancellingTheConfirmationDoesNotReadTheLibraryAgain() async throws {
        let (model, server) = try await connectedLibrary()
        server.outcome = .cancelled
        model.changeTrash([server.deletedKey], action: .trash)
        try await settle(model) { server.listings == [.trash] }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(server.listings, [.trash])
        XCTAssertEqual(server.deletions, 0)
        XCTAssertNil(model.errorMessage)
        let permitted = try await model.ordinaryAccess(server.deletedKey)
        XCTAssertTrue(permitted)
    }

    @MainActor private func connectedLibrary() async throws -> (LibraryModel, ImmichTrashServer) {
        let server = ImmichTrashServer()
        let model = try LibraryModel(runtime: RustRuntime(root: FixtureCatalog.directory())) {
            try server.execute($0)
        }
        model.send(["type": .string("initialize"), "scope": .string("apple")])
        try await settle(model) { !model.status.isEmpty }
        _ = model.configure(address: "https://photos.example/api", apiKey: "fixture", allowHTTP: false)
        try await settle(model) { server.listings.contains(.library) }
        XCTAssertNil(model.errorMessage)
        let photo = try await model.loadFixturePhoto()
        server.scope = try XCTUnwrap(photo.assets.first?.key.scope)
        let permitted = try await model.ordinaryAccess(server.deletedKey)
        XCTAssertTrue(permitted)
        server.forgetListings()
        return (model, server)
    }

    @MainActor private func settle(_ model: LibraryModel, _ condition: @MainActor () -> Bool) async throws {
        for _ in 0 ..< 500 {
            if condition(), !model.isBusy {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("The library did not finish its work: \(model.errorMessage ?? model.status)")
        throw CancellationError()
    }
}
