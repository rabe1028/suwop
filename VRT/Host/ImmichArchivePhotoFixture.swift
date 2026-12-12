import Combine
import SuwopShell

/// Real core, model, scene authority, native HTTP submission and confirmation
/// gates. Only storage, transport and synthetic raster bytes are substituted.
@MainActor final class ImmichArchivePhotoFixture: ObservableObject {
    enum PersistFault { case none, beforeWrite, afterWrite }
    static let sceneID = ImmichLockedFixtureData.sceneID
    let runtime: RustRuntime
    let shell: AppleShell
    let server: ImmichArchiveFixtureServer
    let appleAssets: [StoredAsset]
    private(set) var model: LibraryModel?
    private(set) var journal: FixtureCatalog
    private(set) var beforeIntent: [String]?
    private var initialWrites = 0
    var writes: Int {
        journal.writes - initialWrites
    }

    @Published private(set) var confirmationRequests = 0
    private(set) var confirmations: [ImmichArchivePrompt] = []
    private(set) var issuedPUTs: [HttpRequest] = []
    private(set) var returnedStatuses: [Int64] = []
    private(set) var durableBeforePUT = false
    private(set) var deviceAuthCalls = 0
    var accept = true
    var holdConfirmation = false
    var heldConfirmation: CheckedContinuation<Void, Never>?
    var persistFault = PersistFault.none {
        didSet {
            do {
                beforeIntent = try journal.contents()
                try journal.execute("DROP TRIGGER IF EXISTS block_intent")
                let condition: String
                switch persistFault {
                case .beforeWrite: condition = "1"

                default: return
                }
                try journal
                    .execute("CREATE TRIGGER block_intent BEFORE INSERT ON journal WHEN NEW.family=6 AND " + condition +
                        " BEGIN SELECT RAISE(ABORT,'fixture'); END")
            } catch { preconditionFailure("Fixture trigger unavailable") }
        }
    }

    var unavailableReadState = false {
        didSet {
            do { try journal.put(unavailableReadState, key: "vrt.visibility.unsettled") } catch {
                preconditionFailure("Fixture settlement fault unavailable")
            }
        }
    }

    var holdQueuedPUT = false
    var heldQueuedPUT: CheckedContinuation<Void, Never>?
    var holdSubmittedResponse = false
    var heldSubmittedResponse: CheckedContinuation<Void, Never>?
    var allowDeviceAuth = false

    init(
        visibility: String = "timeline",
        video: Bool = false,
        liveParent: Bool = false,
        appleCopy: Bool = false,
        protectedSource: Bool = false,
        persisted: FixtureCatalog? = nil,
        sharedServer: ImmichArchiveFixtureServer? = nil
    ) throws {
        let root = persisted?.root ?? FixtureCatalog.directory()
        runtime = try RustRuntime(root: root)
        shell = try AppleShell(root: root)
        server = try sharedServer ?? ImmichArchiveFixtureServer(
            visibility: visibility,
            video: video,
            liveParent: liveParent
        )
        appleAssets = appleCopy ? [ImmichVisibilityFixtureData.appleCopy()] : []
        journal = try persisted ?? FixtureCatalog(
            root: root,
            appleScope: ImmichVisibilityFixtureData.appleScope,
            connection: ConnectionSettings(
                address: ImmichArchiveFixtureServer.endpoint,
                allowHTTP: false,
                credentialID: "ordinary-archive-key"
            ),
            immichConnections: [
                ImmichConnection(
                    scope: ImmichArchiveFixtureServer.scope,
                    settings: ConnectionSettings(
                        address: ImmichArchiveFixtureServer.endpoint,
                        allowHTTP: false,
                        credentialID: "ordinary-archive-key"
                    ),
                    version: Version(major: 2, minor: 0, patch: 0)
                ),
            ],
            protectedEntries: protectedSource ? [
                FixtureProtection(
                    id: "77777777-7777-4777-8777-777777777777",
                    key: ImmichArchiveFixtureServer.key
                ),
            ] : []
        )
    }

    func start() async throws -> LibraryModel {
        configureNativeSeams()
        let library = LibraryModel(
            runtime: runtime,
            shell: shell,
            thumbnailEffect: { _, _ in ProtectedPhotoFixture.raster() },
            executeEffect: { [weak self] operation, context in
                guard let self else { throw CancellationError() }
                return try await execute(operation, context: context)
            }
        )
        library.send(["type": .string("initialize"), "scope": .string(journal.appleScope)])
        try await settle { !library.isBusy && !library.status.isEmpty }
        library.refresh()
        try await settle { !library.isBusy }
        model = library
        initialWrites = journal.writes
        library.immichArchive.sceneChanged(sceneID: Self.sceneID, phase: .active)
        library.immichArchive.open(sceneID: Self.sceneID)
        try await settle { !library.immichArchive.busy && library.immichArchive.view(for: Self.sceneID) != nil }
        return library
    }

    private func configureNativeSeams() {
        shell.httpTransport = { [weak self] request, submission in
            try submission?.submit {}
            guard let self else { throw CancellationError() }
            let response = try server.execute(request)
            if holdSubmittedResponse, request.method == "PUT" {
                await withCheckedContinuation { heldSubmittedResponse = $0 }
            }
            return response
        }
        shell.presentArchiveConfirmation = { [weak self] prompt, _ in
            guard let self else { throw CancellationError() }
            confirmations.append(prompt)
            if holdConfirmation {
                await withCheckedContinuation { heldConfirmation = $0 }
            }
            return accept
        }
        shell.protectedAccess.authentication.makeEvaluation = { [weak self] in
            .init(start: { _, reply in
                self?.deviceAuthCalls += 1
                reply(self?.allowDeviceAuth == true ? .success : .failed)
                return true
            })
        }
        server.beforeMutation = { [weak self] request in
            guard let self else { throw CancellationError() }
            durableBeforePUT = journal.immichVisibilityOperations.contains {
                $0.kind == .ordinaryArchive && $0.key == ImmichArchiveFixtureServer.key && $0.outcome == .unknown
                    && !$0.witnessDigest.isEmpty && $0.to.rawValue == request.body["visibility"].string
            }
            guard durableBeforePUT else { throw SuwopError("Ordinary PUT preceded durable exact-source intent") }
        }
    }

    func execute(_ operation: ShellOperation, context: ContentPresentationContext) async throws -> JSONValue {
        switch operation.type {
        case "readCredential": return .string(ImmichArchiveFixtureServer.apiKey)
        case "appleScanOpen": return try .from(LibrarySnapshot(
                provider: .apple, scope: journal.appleScope, assets: appleAssets, access: .full
            ))
        case "confirmImmichArchive":
            confirmationRequests += 1
            return try await shell.execute(operation, context: context)
        case "http": return try await http(operation, context: context)
        default: return try await shell.execute(operation, context: context)
        }
    }

    private func http(_ operation: ShellOperation, context: ContentPresentationContext) async throws -> JSONValue {
        let request = try (operation.data ?? .null).decode(HttpRequest.self)
        let put = request.method == "PUT"
        if put {
            issuedPUTs.append(request)
            if holdQueuedPUT {
                await withCheckedContinuation { heldQueuedPUT = $0 }
            }
        }
        let result = try await shell.execute(operation, context: context)
        if put {
            try returnedStatuses.append(result.decode(HttpResponse.self).status)
        }
        return result
    }

    func prepare(_ to: ImmichArchiveDestination, operationID: String? = nil) {
        if let operationID {
            model?.immichArchive.prepare(
                key: ImmichArchiveFixtureServer.key, to: to, sceneID: Self.sceneID, operationID: operationID
            )
        } else {
            model?.immichArchive.prepare(key: ImmichArchiveFixtureServer.key, to: to, sceneID: Self.sceneID)
        }
    }

    func drainNonmutatingCleanup(_ initial: [EffectRequest]) async throws {
        var pending = initial
        let context = shell.beginWorkflow()
        let cleanupTypes: Set = [
            "releaseStagedImage", "releaseAllStagedImages",
        ]
        while !pending.isEmpty {
            let request = pending.removeFirst()
            guard let operation = request.effect["Io"], cleanupTypes.contains(operation.type)
            else {
                throw SuwopError("Denied ordinary action attempted storage, provider or content I/O")
            }
            let value = try await execute(operation, context: context)
            pending += try await runtime.resolve(id: request.id, value: value, error: nil)
        }
        try await model?.immichArchive.receive(runtime.snapshot())
    }

    func releaseHeld() {
        heldConfirmation?.resume()
        heldConfirmation = nil
        heldQueuedPUT?.resume()
        heldQueuedPUT = nil
        heldSubmittedResponse?.resume()
        heldSubmittedResponse = nil
    }

    func settle(_ predicate: @escaping @MainActor () -> Bool) async throws {
        for _ in 0 ..< 1000 {
            if predicate() {
                return
            }
            try await Task.sleep(for: .milliseconds(5))
        }
        throw SuwopError("Ordinary archive fixture did not settle")
    }
}
