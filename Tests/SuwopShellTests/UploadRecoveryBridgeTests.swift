import Foundation
import SuwopShell
import Testing

private struct UploadRecoveryABI {
    let bridge: CoreBridge
    let id = "11111111-1111-4111-8111-111111111111"
    let owner = "22222222-2222-4222-8222-222222222222"
    var state: SavedLibrary
    var trace: [String] = []
    var failCreatedJournal = false
    var origin = JSONValue.null

    init(state: SavedLibrary) throws {
        bridge = try CoreBridge()
        self.state = state
    }

    mutating func initializeAndRefresh() throws {
        try run(["type": .string("initialize"), "scope": .string("library")])
        try run(["type": .string("refresh"), "permission": .bool(false), "now": .number(20)])
        #expect(try bridge.call(2).decode(ViewModel.self).photos.count == 1)
        trace = []
    }

    mutating func run(_ event: [String: JSONValue], failRead: Bool = false) throws {
        var requests = try bridge.call(0, input: .object(event)).decode([EffectRequest].self)
        while !requests.isEmpty {
            let request = requests.removeFirst()
            let operation = try #require(request.effect["Io"])
            trace.append(operation.type)
            let response: (value: JSONValue, error: JSONValue) = if operation.type == "http" {
                try httpReply(
                    operation,
                    failRead: failRead
                )
            } else if try shouldFailPersistence(operation) {
                try (.null, .from(ShellFailure.failed("created journal failed")))
            } else {
                try (nativeReply(operation), .null)
            }
            requests += try bridge.call(1, input: .object([
                "id": .number(Double(request.id)), "response": .object([
                    "value": response.value,
                    "error": response.error,
                ]),
            ])).decode([EffectRequest].self)
        }
    }

    private mutating func nativeReply(_ operation: ShellOperation) throws -> JSONValue {
        switch operation.type {
        case "randomId": return .string("33333333-3333-4333-8333-333333333333")
        case "readState": return try .from(state)
        case "persist": state = try #require(operation.data).decode(SavedLibrary.self)
            return .null
        case "appleScan": return try .from(LibrarySnapshot(
                provider: .apple, scope: "library", assets: [uploadFixture()], access: .full
            ))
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

    private func shouldFailPersistence(_ operation: ShellOperation) throws -> Bool {
        guard operation.type == "persist", failCreatedJournal else { return false }
        return try !#require(operation.data).decode(SavedLibrary.self).pendingUploads.isEmpty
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

    private mutating func httpReply(_ operation: ShellOperation, failRead: Bool) throws -> (JSONValue, JSONValue) {
        let http = try #require(operation.data).decode(HttpRequest.self)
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
            let token = try #require(state.uploadIntents.first).token
            let row: [String: JSONValue] = [
                "id": .string(token), "action": .string("reject"), "reason": .string("duplicate"),
                "assetId": .string(id), "isTrashed": .bool(false),
            ]
            body = .object(["results": .array([.object(row)])])
        } else if http.url.contains("metadata/suwop.upload-origin.v1") {
            body = .object(["key": .string("suwop.upload-origin.v1"), "value": origin])
        } else if http.method == "POST" {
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

@Test func forgettingAnUploadJournalUsesOnlyConfirmationAndLocalPersistenceAcrossABI() throws {
    var driver = try UploadRecoveryABI(state: SavedLibrary(
        appleScope: "library",
        connection: ConnectionSettings(address: "https://photos.example/api", allowHTTP: false, credentialID: "key"),
        immichConnections: [
            ImmichConnection(
                scope: "https://photos.example/api" + "#22222222-2222-4222-8222-222222222222",
                settings: ConnectionSettings(
                    address: "https://photos.example/api",
                    allowHTTP: false,
                    credentialID: "key"
                ),
                version: Version(major: 2, minor: 0, patch: 0)
            ),
        ],
        schemaVersion: 12
    ))
    try driver.initializeAndRefresh()
    try driver.run([
        "type": .string("copy"), "keys": .from([uploadFixture().key]),
        "intent": .string("move"), "id": .string("receipt"), "now": .number(20),
    ], failRead: true)
    let pending = try #require(driver.state.pendingUploads.first)
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    let snapshots = try encoder.encode(driver.state.snapshots)
    let receipts = try encoder.encode(driver.state.receipts)
    driver.trace = []
    try driver.run([
        "type": .string("forgetUploadRecord"), "key": .from(pending.key),
    ])
    #expect(driver.trace == ["confirmForgetUpload", "persist"])
    #expect(driver.state.pendingUploads.isEmpty)
    #expect(try encoder.encode(driver.state.snapshots) == snapshots)
    #expect(try encoder.encode(driver.state.receipts) == receipts)
    let view = try driver.bridge.call(2).decode(ViewModel.self)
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

@Test func createdUploadJournalSurvivesABIReadFailureAndRestartCancellation() throws {
    let state = SavedLibrary(
        appleScope: "library",
        connection: ConnectionSettings(address: "https://photos.example/api", allowHTTP: false, credentialID: "key"),
        immichConnections: [
            ImmichConnection(
                scope: "https://photos.example/api" + "#22222222-2222-4222-8222-222222222222",
                settings: ConnectionSettings(
                    address: "https://photos.example/api",
                    allowHTTP: false,
                    credentialID: "key"
                ),
                version: Version(major: 2, minor: 0, patch: 0)
            ),
        ],
        schemaVersion: 12
    )
    let copy: [String: JSONValue] = try [
        "type": .string("copy"),
        "keys": .from([uploadFixture().key]),
        "intent": .string("move"),
        "id": .string("receipt"),
        "now": .number(20),
    ]
    var first = try UploadRecoveryABI(state: state)
    try first.initializeAndRefresh()
    try first.run(copy, failRead: true)
    #expect(first.state.pendingUploads.count == 1)
    #expect(first.state.pendingUploads.first?.phase == .metadataPending)
    #expect(first.state.pendingUploads.first?.key.assetID == first.id)
    #expect(first.trace.filter { $0.hasPrefix("POST ") }.count == 1)
    #expect(!first.trace.contains { $0.hasPrefix("PUT ") })
    var restarted = try UploadRecoveryABI(state: first.state)
    try restarted.initializeAndRefresh()
    // Each explicit user retry uses a fresh receipt ID, as the app does.
    var retry = copy
    retry["id"] = .string("retry")
    try restarted.run(retry)
    #expect(restarted.trace.contains("confirmUploadResume"))
    #expect(!restarted.trace.contains { $0.hasPrefix("POST ") || $0.hasPrefix("PUT ") })
    #expect(restarted.state.pendingUploads.first?.phase == .metadataPending)
    let view = try restarted.bridge.call(2).decode(ViewModel.self)
    #expect(!view.busy && view.error != nil)
    #expect(view.state.receipts.first?.phase == .copying)
}

@Test func preUploadIntentSurvivesFailedCreatedSaveAndReconcilesAcrossABI() throws {
    var first = try UploadRecoveryABI(state: SavedLibrary(
        appleScope: "library",
        connection: ConnectionSettings(address: "https://photos.example/api", allowHTTP: false, credentialID: "key"),
        immichConnections: [
            ImmichConnection(
                scope: "https://photos.example/api" + "#22222222-2222-4222-8222-222222222222",
                settings: ConnectionSettings(
                    address: "https://photos.example/api",
                    allowHTTP: false,
                    credentialID: "key"
                ),
                version: Version(major: 2, minor: 0, patch: 0)
            ),
        ],
        schemaVersion: 12
    ))
    let copy: [String: JSONValue] = try [
        "type": .string("copy"), "keys": .from([uploadFixture().key]),
        "intent": .string("move"), "id": .string("receipt"), "now": .number(20),
    ]
    try first.initializeAndRefresh()
    first.failCreatedJournal = true
    try first.run(copy)
    #expect(first.state.uploadIntents.count == 1)
    #expect(first.state.pendingUploads.isEmpty)
    #expect(first.trace.filter { $0 == "POST https://photos.example/api/assets" }.count == 1)
    #expect(!first.trace.contains { $0.hasPrefix("PUT ") })
    var restarted = try UploadRecoveryABI(state: first.state)
    restarted.origin = first.origin
    try restarted.initializeAndRefresh()
    // Each explicit user retry uses a fresh receipt ID, as the app does.
    var retry = copy
    retry["id"] = .string("retry")
    try restarted.run(retry)
    #expect(restarted.trace.contains("POST https://photos.example/api/assets/bulk-upload-check"))
    #expect(restarted.trace
        .contains("GET https://photos.example/api/assets/\(first.id)/metadata/suwop.upload-origin.v1"))
    #expect(!restarted.trace.contains("POST https://photos.example/api/assets"))
    #expect(!restarted.trace.contains { $0.hasPrefix("PUT ") })
    #expect(restarted.trace.contains("confirmUploadResume"))
    #expect(restarted.state.uploadIntents.isEmpty)
    #expect(restarted.state.pendingUploads.count == 1)
    let view = try restarted.bridge.call(2).decode(ViewModel.self)
    #expect(!view.busy && view.error != nil)
}

@Test func forgettingAnUnknownUploadIntentTouchesOnlyLocalStateAcrossABI() throws {
    var driver = try UploadRecoveryABI(state: SavedLibrary(
        appleScope: "library",
        connection: ConnectionSettings(address: "https://photos.example/api", allowHTTP: false, credentialID: "key"),
        immichConnections: [
            ImmichConnection(
                scope: "https://photos.example/api" + "#22222222-2222-4222-8222-222222222222",
                settings: ConnectionSettings(
                    address: "https://photos.example/api",
                    allowHTTP: false,
                    credentialID: "key"
                ),
                version: Version(major: 2, minor: 0, patch: 0)
            ),
        ],
        schemaVersion: 12
    ))
    try driver.initializeAndRefresh()
    driver.failCreatedJournal = true
    try driver.run([
        "type": .string("copy"), "keys": .from([uploadFixture().key]),
        "intent": .string("move"), "id": .string("receipt"), "now": .number(20),
    ])
    let intent = try #require(driver.state.uploadIntents.first)
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    let receipts = try encoder.encode(driver.state.receipts)
    let snapshots = try encoder.encode(driver.state.snapshots)
    driver.trace = []
    try driver.run([
        "type": .string("forgetUploadIntent"), "scope": .string(intent.scope), "token": .string(intent.token),
    ])
    #expect(driver.trace == ["confirmForgetUploadIntent", "persist"])
    #expect(driver.state.uploadIntents.isEmpty && driver.state.pendingUploads.isEmpty)
    #expect(try encoder.encode(driver.state.receipts) == receipts)
    #expect(try encoder.encode(driver.state.snapshots) == snapshots)
}
