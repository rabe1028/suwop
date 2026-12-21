import Foundation
import SuwopShell
import Testing

private struct UploadRecoveryABI {
    let bridge: CoreBridge
    let id = "11111111-1111-4111-8111-111111111111"
    let owner = "22222222-2222-4222-8222-222222222222"
    let root: URL
    var trace: [String] = []
    var failCreatedJournal = false
    var origin = JSONValue.null

    init(root: URL) throws {
        self.root = root
        bridge = try CoreBridge(root: root)
    }

    func pending() async throws -> [PendingUpload] {
        try await bridge.query.journalPage(.init(family: .pendingUpload, limit: 100)).map {
            guard case let .pendingUpload(row) = $0.record else { throw SuwopError("Expected pending upload") }
            return row
        }
    }

    func intents() async throws -> [UploadIntent] {
        try await bridge.query.journalPage(.init(family: .uploadIntent, limit: 100)).map {
            guard case let .uploadIntent(row) = $0.record else { throw SuwopError("Expected upload intent") }
            return row
        }
    }

    func receipts() async throws -> [ReceiptSummary] {
        try await bridge.query.receipts(.init(limit: 100))
    }

    func source() async throws -> AssetReply {
        try await bridge.query.assetRecord(.init(key: uploadFixture().key))
    }

    mutating func initializeAndRefresh(restarting: Bool = false) async throws {
        try await run(["type": .string("initialize"), "scope": .string("library")])
        if !restarting {
            try await run([
                "type": .string("configure"), "address": .string("https://photos.example/api"),
                "key": .string("fixture"), "allowHTTP": .bool(false),
                "id": .string("44444444-4444-4444-8444-444444444444"), "now": .number(20),
            ])
        }
        try await run(["type": .string("refresh"), "permission": .bool(false), "now": .number(20)])
        let record = try await source()
        #expect(record.asset?.key == uploadFixture().key)
        trace = []
    }

    private func journalFailure(_ enabled: Bool) throws {
        let sql = enabled
            ? "CREATE TRIGGER fail_created BEFORE INSERT ON journal BEGIN SELECT RAISE(ABORT, 'created'); END"
            : "DROP TRIGGER fail_created"
        try executeFixtureSQL(root, sql)
    }

    mutating func run(_ event: [String: JSONValue], failRead: Bool = false) async throws {
        var requests = try bridge.call(0, input: .object(event)).decode([EffectRequest].self)
        while !requests.isEmpty {
            let request = requests.removeFirst()
            let operation = try #require(request.effect["Io"])
            trace.append(operation.type)
            let response: (value: JSONValue, error: JSONValue) = if operation.type == "http" {
                try await httpReply(
                    operation,
                    failRead: failRead
                )
            } else {
                try (nativeReply(operation), .null)
            }
            let reject = failCreatedJournal && trace.last == "POST https://photos.example/api/assets"
            if reject {
                try journalFailure(true)
            }
            requests += try bridge.call(1, input: .object([
                "id": .number(Double(request.id)), "response": .object([
                    "value": response.value,
                    "error": response.error,
                ]),
            ])).decode([EffectRequest].self)
            if reject {
                try journalFailure(false)
            }
        }
    }

    private mutating func nativeReply(_ operation: ShellOperation) throws -> JSONValue {
        switch operation.type {
        case "randomId": return .string("33333333-3333-4333-8333-333333333333")
        case "saveCredential": return .null
        case "appleScanOpen":
            let snapshot = LibrarySnapshot(provider: .apple, scope: "library", assets: [uploadFixture()], access: .full)
            return try .from(snapshot)
        case "readCredential": return .string("fixture")
        case "workspace": return .string("/tmp/upload-recovery")
        case "appleExport":
            let asset = uploadFixture()
            let file = try TransferFile(
                resource: #require(asset.resources.first),
                path: "/tmp/original.jpg",
                signature: uploadSignature()
            )
            return try .from(TransferBundle(assets: [asset], files: [file]))
        case "hashFile": return try .from(HashResult(
                sha1: String(repeating: "a", count: 40),
                signature: uploadSignature()
            ))
        case "cleanup": return .null
        default: return try confirmationReply(operation)
        }
    }

    private func confirmationReply(_ operation: ShellOperation) throws -> JSONValue {
        switch operation.type {
        case "confirmUploadResume":
            let prompt = try #require(operation.data?["prompt"]).decode(UploadResumePrompt.self)
            #expect(prompt.key.assetID == id && prompt.source.key.assetID == "source")
            return .bool(false)
        case "confirmForgetUpload":
            let prompt = try #require(operation.data?["prompt"]).decode(UploadForgetPrompt.self)
            #expect(prompt.key.assetID == id && prompt.name == "original.jpg")
            return .bool(true)
        case "confirmForgetUploadIntent":
            let prompt = try #require(operation.data?["prompt"]).decode(UploadIntentForgetPrompt.self)
            #expect(prompt.token == "33333333-3333-4333-8333-333333333333" && prompt.name == "original.jpg")
            return .bool(true)
        default: throw SuwopError("Unexpected upload effect: \(operation.type)")
        }
    }

    private mutating func httpReply(
        _ operation: ShellOperation,
        failRead: Bool
    ) async throws -> (JSONValue, JSONValue) {
        let http = try #require(operation.data).decode(HttpRequest.self)
        if http.method == "GET", http.url.contains("/assets/" + id) {
            let auth = try #require(http.ordinaryContentAuthorization)
            #expect(auth.purpose == .destinationReadback)
            #expect(auth.sourceKeys.map(\.assetID) == [id])
            #expect(!auth.expectedRevision.isEmpty)
        }
        trace.append(http.method + " " + http.url)
        var body = JSONValue.null
        var error = JSONValue.null
        if http.url.hasSuffix("server/version") {
            body = try .from(Version(major: 3, minor: 2, patch: 4))
        } else if http.url.hasSuffix("users/me") {
            body = .object(["id": .string(owner)])
        } else if http.url.hasSuffix("search/metadata") {
            body = .object(["assets": .object(["items": .array([]), "nextCursor": .null])])
        } else if http.url.hasSuffix("assets/bulk-upload-check") {
            let rows = try await intents()
            let token = try #require(rows.first).token
            let row: [String: JSONValue] = [
                "id": .string(token), "action": .string("reject"), "reason": .string("duplicate"),
                "assetId": .string(id), "isTrashed": .bool(false),
            ]
            body = .object(["results": .array([.object(row)])])
        } else if http.url.contains("metadata/suwop.upload-origin.v1") {
            body = .object(["key": .string("suwop.upload-origin.v1"), "value": origin])
        } else if http.method == "POST" {
            let rows = try await intents()
            #expect(rows.count == 1)
            let data = try #require(http.fields["metadata"]).data(using: .utf8)
            let markers = try Wire.decoder().decode([JSONValue].self, from: #require(data))
            origin = try #require(markers.first)["value"]
            body = .object(["id": .string(id), "status": .string("created")])
        } else if http.downloadPath == nil {
            if failRead {
                error = try .from(ShellFailure.failed("read failed"))
            }
            body = uploadNative(id: id, owner: owner)
        }
        return try (.from(HttpResponse(body: body, path: http.downloadPath, status: 200)), error)
    }
}

@Test func forgettingAnUploadJournalUsesOnlyConfirmationAndLocalPersistenceAcrossABI() async throws {
    let root = testCatalogRoot()
    defer { try? FileManager.default.removeItem(at: root) }
    var driver = try UploadRecoveryABI(root: root)
    try await driver.initializeAndRefresh()
    try await driver.run([
        "type": .string("copy"), "keys": .from([uploadFixture().key]),
        "intent": .string("move"), "id": .string("receipt"), "now": .number(20),
    ], failRead: true)
    let pending = try #require(await driver.pending().first)
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    let snapshots = try await encoder.encode(driver.source())
    let receipts = try await encoder.encode(driver.receipts())
    driver.trace = []
    try await driver.run([
        "type": .string("forgetUploadRecord"), "key": .from(pending.key),
    ])
    #expect(driver.trace == ["confirmForgetUpload"])
    #expect(try await (driver.pending()).isEmpty)
    #expect(try await encoder.encode(driver.source()) == snapshots)
    #expect(try await encoder.encode(driver.receipts()) == receipts)
    let view = try driver.bridge.call(2).decode(ShellView.self)
    #expect(!view.busy && view.error == nil)
}

private func uploadFixture() -> StoredAsset {
    let resource = PhotoResource(
        id: "original",
        name: "original.jpg",
        role: .image,
        sha1: String(repeating: "a", count: 40),
        bytes: 12
    )
    return StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "library", assetID: "source"),
        name: "original.jpg",
        capturedAt: Date(timeIntervalSince1970: 20),
        revision: "source-revision",
        resources: [resource]
    )
}

private func uploadSignature() -> FileSignature {
    FileSignature(bytes: 12, sha256: String(repeating: "b", count: 64))
}

private func uploadNative(id: String, owner: String) -> JSONValue {
    .object([
        "id": .string(id), "ownerId": .string(owner), "type": .string("IMAGE"),
        "originalFileName": .string("original.jpg"), "checksum": .string(String(repeating: "a", count: 40)),
        "fileCreatedAt": .string("1970-01-01T00:00:10Z"), "fileModifiedAt": .string("1970-01-01T00:00:10Z"),
        "updatedAt": .string("1970-01-01T00:00:10Z"), "isFavorite": .bool(false), "isOffline": .bool(false),
        "isTrashed": .bool(false), "isEdited": .bool(false), "isExternal": .bool(false),
        "exifInfo": .object(["dateTimeOriginal": .string("1970-01-01T00:00:10Z"), "fileSizeInByte": .number(12)]),
    ])
}

@Test func createdUploadJournalSurvivesABIReadFailureAndRestartCancellation() async throws {
    let root = testCatalogRoot()
    defer { try? FileManager.default.removeItem(at: root) }
    let copy: [String: JSONValue] = try [
        "type": .string("copy"),
        "keys": .from([uploadFixture().key]),
        "intent": .string("move"),
        "id": .string("receipt"),
        "now": .number(20),
    ]
    var first = try UploadRecoveryABI(root: root)
    try await first.initializeAndRefresh()
    try await first.run(copy, failRead: true)
    #expect(try await (first.pending()).count == 1)
    #expect(try await (first.pending()).first?.phase == .metadataPending)
    #expect(try await (first.pending()).first?.key.assetID == first.id)
    #expect(first.trace.filter { $0.hasPrefix("POST ") }.count == 1)
    #expect(!first.trace.contains { $0.hasPrefix("PUT ") })
    var restarted = try UploadRecoveryABI(root: root)
    try await restarted.initializeAndRefresh(restarting: true)
    // Each explicit user retry uses a fresh receipt ID, as the app does.
    var retry = copy
    retry["id"] = .string("retry")
    try await restarted.run(retry)
    #expect(restarted.trace.contains("confirmUploadResume"))
    #expect(!restarted.trace.contains { $0.hasPrefix("POST ") || $0.hasPrefix("PUT ") })
    #expect(try await (restarted.pending()).first?.phase == .metadataPending)
    let view = try restarted.bridge.call(2).decode(ShellView.self)
    #expect(!view.busy && view.error != nil)
    #expect(try await (restarted.receipts()).first?.phase == .copying)
}

@Test func preUploadIntentSurvivesFailedCreatedSaveAndReconcilesAcrossABI() async throws {
    let root = testCatalogRoot()
    defer { try? FileManager.default.removeItem(at: root) }
    var first = try UploadRecoveryABI(root: root)
    let copy: [String: JSONValue] = try [
        "type": .string("copy"), "keys": .from([uploadFixture().key]),
        "intent": .string("move"), "id": .string("receipt"), "now": .number(20),
    ]
    try await first.initializeAndRefresh()
    first.failCreatedJournal = true
    try await first.run(copy)
    #expect(try await (first.intents()).count == 1)
    #expect(try await (first.pending()).isEmpty)
    #expect(first.trace.filter { $0 == "POST https://photos.example/api/assets" }.count == 1)
    #expect(!first.trace.contains { $0.hasPrefix("PUT ") })
    var restarted = try UploadRecoveryABI(root: root)
    restarted.origin = first.origin
    try await restarted.initializeAndRefresh(restarting: true)
    // Each explicit user retry uses a fresh receipt ID, as the app does.
    var retry = copy
    retry["id"] = .string("retry")
    try await restarted.run(retry)
    #expect(restarted.trace.contains("POST https://photos.example/api/assets/bulk-upload-check"))
    #expect(restarted.trace
        .contains("GET https://photos.example/api/assets/\(first.id)/metadata/suwop.upload-origin.v1"))
    #expect(!restarted.trace.contains("POST https://photos.example/api/assets"))
    #expect(!restarted.trace.contains { $0.hasPrefix("PUT ") })
    #expect(restarted.trace.contains("confirmUploadResume"))
    #expect(try await (restarted.intents()).isEmpty)
    #expect(try await (restarted.pending()).count == 1)
    let view = try restarted.bridge.call(2).decode(ShellView.self)
    #expect(!view.busy && view.error != nil)
}

@Test func forgettingAnUnknownUploadIntentTouchesOnlyLocalStateAcrossABI() async throws {
    let root = testCatalogRoot()
    defer { try? FileManager.default.removeItem(at: root) }
    var driver = try UploadRecoveryABI(root: root)
    try await driver.initializeAndRefresh()
    driver.failCreatedJournal = true
    try await driver.run([
        "type": .string("copy"), "keys": .from([uploadFixture().key]),
        "intent": .string("move"), "id": .string("receipt"), "now": .number(20),
    ])
    let intent = try #require(await driver.intents().first)
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    let receipts = try await encoder.encode(driver.receipts())
    let snapshots = try await encoder.encode(driver.source())
    driver.trace = []
    try await driver.run([
        "type": .string("forgetUploadIntent"), "scope": .string(intent.scope), "token": .string(intent.token),
    ])
    #expect(driver.trace == ["confirmForgetUploadIntent"])
    #expect(try await (driver.intents()).isEmpty)
    #expect(try await (driver.pending()).isEmpty)
    #expect(try await encoder.encode(driver.receipts()) == receipts)
    #expect(try await encoder.encode(driver.source()) == snapshots)
}
