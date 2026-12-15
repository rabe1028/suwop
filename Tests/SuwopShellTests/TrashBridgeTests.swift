import SuwopShell
import Testing

private let remotePhoto = "11111111-1111-4111-8111-111111111111"
private let remoteOwner = "22222222-2222-4222-8222-222222222222"

@MainActor private final class TrashBridgeShell {
    let runtime: RustRuntime
    var deleted = false
    var mutations: [String] = []

    init(runtime: RustRuntime) {
        self.runtime = runtime
    }

    var photo: JSONValue {
        .object([
            "id": .string(remotePhoto), "ownerId": .string(remoteOwner), "type": .string("IMAGE"),
            "originalFileName": .string("edited.jpg"), "checksum": .string(String(repeating: "1", count: 40)),
            "fileCreatedAt": .string("2025-07-01T00:00:00Z"), "fileModifiedAt": .string("2025-07-01T00:00:00Z"),
            "updatedAt": .string(deleted ? "trashed" : "active"),
            "isFavorite": .bool(true), "isEdited": .bool(true), "isOffline": .bool(false), "isTrashed": .bool(deleted),
            "libraryId": .null, "exifInfo": .object(["fileSizeInByte": .number(12)]),
        ])
    }

    func handle(_ initial: [EffectRequest]) async throws {
        var requests = initial
        while !requests.isEmpty {
            let request = requests.removeFirst()
            let operation = try #require(request.effect["Io"])
            let data = operation.data ?? .null
            let value: JSONValue
            switch operation.type {
            case "saveCredential", "removeCredential": value = .null
            case "appleScanOpen":
                let scope = try data["scope"].decode(String.self)
                value = try .from(LibrarySnapshot(provider: .apple, scope: scope, access: .full))
            case "confirmTrash":
                let prompt = try data["prompt"].decode(TrashPrompt.self)
                #expect(prompt.names == ["edited.jpg"])
                #expect(prompt.action == .trash ? prompt.retentionDays == 30 : prompt.retentionDays == nil)
                value = .bool(true)
            case "http": value = try await http(data.decode(HttpRequest.self))
            default: throw SuwopError("Unexpected test effect: \(operation.type)")
            }
            requests += try await runtime.resolve(id: request.id, value: value, error: nil)
        }
    }

    private func http(_ request: HttpRequest) async throws -> JSONValue {
        let body: JSONValue
        if request.url.hasSuffix("/server/version") {
            body = .object([
                "major": .number(3),
                "minor": .number(2),
                "patch": .number(4),
            ])
        } else if request.url.hasSuffix("/users/me") {
            body = .object(["id": .string(remoteOwner)])
        } else if request.url.hasSuffix("/config") {
            body = .object([
                "trash": .object([
                    "enabled": .bool(true),
                    "days": .number(30),
                ]),
            ])
        } else if request.method == "DELETE" || request.url.hasSuffix("/trash/restore/assets") {
            let rows = try await runtime.query.journalPage(.init(family: .trash, limit: 100))
            guard case let .trash(intent) = rows.first?.record else { throw SuwopError("Missing trash intent") }
            #expect(intent.assets.map(\.key.assetID) == [remotePhoto])
            let payload = request.body
            #expect(try payload["ids"].decode([String].self) == [remotePhoto])
            let fields = try payload.decode([String: JSONValue].self)
            #expect(Set(fields.keys) == Set(request.method == "DELETE" ? ["ids", "force"] : ["ids"]))
            if request.method == "DELETE" {
                #expect(try payload["force"].decode(Bool.self) == false)
            }
            deleted = request.method == "DELETE"
            mutations.append(request.method)
            body = deleted ? .null : .object(["count": .number(1)])
        } else if request.url.hasSuffix("/assets/\(remotePhoto)") {
            body = photo
        } else if request.url.contains("/asset-files?") {
            body = .array([])
        } else if request.url.hasSuffix("/search/metadata") {
            body = .object(["assets": .object(["items": .array([photo]), "nextCursor": .null])])
        } else {
            throw SuwopError("Unexpected test HTTP request")
        }
        return try .from(HttpResponse(body: body, status: 200))
    }
}

@Test @MainActor func trashAndRestoreTraverseTheRealRustABIWithADurableWriteFence() async throws {
    let runtime = try RustRuntime(root: testCatalogRoot())
    let shell = TrashBridgeShell(runtime: runtime)
    try await shell.handle(runtime.update(.object(["type": .string("initialize"), "scope": .string("apple")])))
    try await shell.handle(runtime.update(.object([
        "type": .string("configure"), "address": .string("https://photos.example/api"), "key": .string("fixture"),
        "allowHTTP": .bool(false), "id": .string("33333333-3333-4333-8333-333333333333"), "now": .number(1_800_000_000),
    ])))
    let initial = try await runtime.snapshot()
    #expect(initial.view.error == nil)
    let query = try await runtime.query
    let photos = try await query.gallery()
    let key = try #require(photos.first?.preview.key)
    #expect(key.provider == .immich)
    try await shell.handle(runtime.update(.object([
        "type": .string("changeTrash"), "keys": .from([key]), "action": .string("trash"),
        "id": .string("44444444-4444-4444-8444-444444444444"),
    ])))
    let afterTrash = try await runtime.snapshot()
    let remaining = try await query.gallery()
    #expect(afterTrash.view.error == nil && remaining.isEmpty)
    #expect(try await query.trashSummary().pending == 0)
    try await shell.handle(runtime.update(.object(["type": .string("refreshTrash"), "now": .number(1_800_000_001)])))
    let counts = try await query.trashSummary()
    let scope = try #require(counts.verified)
    let listed = try await query.trashPage(.init(limit: 10, scope: scope))
    #expect(listed.first?.verified == true && listed.first?.item.identity.key == key)
    try await shell.handle(runtime.update(.object([
        "type": .string("changeTrash"), "keys": .from([key]), "action": .string("restore"),
        "id": .string("55555555-5555-4555-8555-555555555555"),
    ])))
    let restored = try await runtime.snapshot()
    let restoredPhotos = try await query.gallery()
    #expect(restored.view.error == nil && restoredPhotos.count == 1)
    #expect(try await query.trashSummary().pending == 0)
    #expect(try await query.receipts(.init(limit: 1)).isEmpty)
    #expect(try await query.assetRecord(.init(key: key)).asset?.isFavorite == true)
    #expect(shell.mutations == ["DELETE", "POST"])
}
