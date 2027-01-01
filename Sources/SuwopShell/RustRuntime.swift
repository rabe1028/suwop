import Foundation

public struct RuntimeSnapshot: Sendable {
    public let revision: UInt64
    public let view: ShellView
    public var catalogSeq: Int64 = 0
    public var query: LibraryQuery?
    public var measuredStart: TimeInterval?
    public var measuredDuration: TimeInterval?
    public var measuredDecodeStart: TimeInterval?
    public var measuredEnd: TimeInterval?

    public init(revision: UInt64, view: ShellView) {
        self.revision = revision
        self.view = view
    }
}

public struct RuntimeProgress: Decodable, Sendable {
    public let version: String
    public let progress: String?
}

public actor RustRuntime {
    public typealias EffectExecutor = @Sendable (ShellOperation) async throws -> JSONValue

    private enum State {
        case active(CoreBridge)
        case retired
        case opening(CoreBridge)
        case closed
    }

    private var state: State
    private var generation = UUID()
    private var hasRetired = false
    private var reopening = false
    private var revision: UInt64 = 0
    private let onRetired: @Sendable (UInt64, BridgeRuntimeRetired) -> Void

    private let root: URL

    public var query: LibraryQuery {
        get throws { try withBridge { $0.query } }
    }

    public init(root: URL, onRetired: @escaping @Sendable (UInt64, BridgeRuntimeRetired) -> Void = { _, _ in }) throws {
        self.root = root
        state = try .active(CoreBridge(root: root))
        self.onRetired = onRetired
    }

    public func reopen(
        scope: String, execute: EffectExecutor, reconnect: (@Sendable () async throws -> Void)? = nil
    ) async throws -> RuntimeSnapshot {
        guard case .retired = state else { throw CancellationError() }
        reopening = true
        defer { reopening = false }
        do {
            let bridge = try CoreBridge(root: root)
            state = .opening(bridge)
            try await drain(
                .object(["type": .string("initialize"), "scope": .string(scope)]),
                on: bridge,
                execute: execute
            )
            let measured = try Self.shellView(bridge)
            if let error = measured.value.error {
                throw SuwopError(error)
            }
            revision &+= 1
            state = .active(bridge)
            guard let reconnect else { return makeSnapshot(measured) }
            try await reconnect()
            return try snapshot()
        } catch {
            state = .closed
            throw error
        }
    }

    private func drain(_ event: JSONValue, on bridge: CoreBridge, execute: EffectExecutor) async throws {
        var pending = try Self.update(event, on: bridge)
        while !pending.isEmpty {
            let request = pending.removeFirst()
            guard let operation = request.effect["Io"] else { throw SuwopError("未知の Rust effect です。") }
            let value: JSONValue?
            let failure: ShellFailure?
            do {
                value = try await execute(operation)
                failure = nil
            } catch {
                value = nil
                failure = ShellFailure(executionError: error)
            }
            pending += try Self.resolve(id: request.id, value: value, error: failure, on: bridge)
        }
    }

    private func withBridge<Value>(_ call: (CoreBridge) throws -> Value) throws -> Value {
        guard case let .active(bridge) = state else {
            if case .closed = state {
                throw SuwopError("写真ライブラリを再起動できませんでした。")
            }
            throw CancellationError()
        }
        do {
            return try call(bridge)
        } catch let error as BridgeRuntimeRetired {
            retire(error)
            throw error
        }
    }

    private func retire(_ error: BridgeRuntimeRetired) {
        state = reopening ? .closed : .retired
        generation = UUID()
        hasRetired = true
        revision &+= 1
        if !reopening {
            onRetired(revision, error)
        }
    }

    public func update(_ event: JSONValue) throws -> [EffectRequest] {
        defer { revision &+= 1 }
        return try withBridge { try tagged(Self.update(event, on: $0)) }
    }

    private static func update(_ event: JSONValue, on bridge: CoreBridge) throws -> [EffectRequest] {
        try bridge.call(0, input: event).decode([EffectRequest].self)
    }

    private func tagged(_ requests: [EffectRequest]) -> [EffectRequest] {
        requests.map { request in
            var request = request
            request.runtimeGeneration = generation
            return request
        }
    }

    public func requireCurrent(_ request: EffectRequest) throws {
        guard case .active = state, request.runtimeGeneration == generation else { throw CancellationError() }
    }

    public func resolve(_ request: EffectRequest, value: JSONValue?, error: ShellFailure?) throws -> [EffectRequest] {
        try requireCurrent(request)
        return try resolveCurrent(id: request.id, value: value, error: error)
    }

    public func resolve(id: UInt32, value: JSONValue?, error: ShellFailure?) throws -> [EffectRequest] {
        // Legacy test and VRT fixtures use bare IDs. They cannot distinguish runtime generations.
        guard !hasRetired else { throw CancellationError() }
        return try resolveCurrent(id: id, value: value, error: error)
    }

    private func resolveCurrent(id: UInt32, value: JSONValue?, error: ShellFailure?) throws -> [EffectRequest] {
        defer { revision &+= 1 }
        return try withBridge { try tagged(Self.resolve(id: id, value: value, error: error, on: $0)) }
    }

    private static func resolve(
        id: UInt32, value: JSONValue?, error: ShellFailure?, on bridge: CoreBridge
    ) throws -> [EffectRequest] {
        let response: JSONValue = try .object(["value": value ?? .null, "error": error.map(JSONValue.from) ?? .null])
        do {
            return try bridge.call(1, input: .object(["id": .number(Double(id)), "response": response]))
                .decode([EffectRequest].self)
        } catch let rejected as BridgeInputRejected {
            // The oversized value never reached the reducer. Complete that exact
            // pending effect with failure so Rust can clear busy and retain its
            // normal uncertainty/cleanup rules. Never repeat the native operation.
            let failure: JSONValue = try .object([
                "value": .null,
                "error": .from(ShellFailure.failed(rejected.message)),
            ])
            return try bridge.call(1, input: .object(["id": .number(Double(id)), "response": failure]))
                .decode([EffectRequest].self)
        }
    }

    public func lockedPage(_ session: ImmichLockedView, after: Int64 = 0) throws -> LockedPage? {
        try withBridge { try $0.lockedPage(session, after: after) }
    }

    public func view() throws -> ShellView {
        try withBridge { try Self.shellView($0).value }
    }

    private static func shellView(_ bridge: CoreBridge) throws -> DecodedMeasurement<ShellView> {
        try bridge.callDecodedMeasured(2, as: ShellView.self)
    }

    /// Query current Rust authority without serializing every photo for each thumbnail.
    public func ordinaryContentRevision(
        keys: [AssetKey],
        expectedRevision: String?,
        requiresPublishedKey: Bool
    ) throws -> String {
        try contentRevision(
            16, keys: keys, expectedRevision: expectedRevision, requiresPublishedKey: requiresPublishedKey
        )
    }

    /// Covers only photos in the trash. Nothing else accepts them as content of the library.
    public func trashContentRevision(key: AssetKey, expectedRevision: String?) throws -> String {
        try contentRevision(32, keys: [key], expectedRevision: expectedRevision, requiresPublishedKey: true)
    }

    private func contentRevision(
        _ action: UInt32,
        keys: [AssetKey],
        expectedRevision: String?,
        requiresPublishedKey: Bool
    ) throws -> String {
        let projection = try withBridge { try $0.call(action, input: .from(keys)) }
        let allowed = try projection["keys"].decode([AssetKey].self)
        guard let current = projection["revision"].string,
              !keys.isEmpty,
              expectedRevision == nil || expectedRevision == current,
              !requiresPublishedKey || keys.allSatisfy(allowed.contains)
        else { throw CancellationError() }
        return current
    }

    /// Whether `ticket` is byte-for-byte the private ticket Core issued to the current
    /// paired raster owner, for `phase` ("read" or "publish"). Request bytes never
    /// appear in the public view, so native adapters ask this instead of routes.
    public func ordinaryLivePairImageTicketIssued(_ ticket: PairImageTicket, phase: String) throws -> Bool {
        let projection = try withBridge {
            try $0.call(19, input: .object(["ticket": .from(ticket), "phase": .string(phase)]))
        }
        guard case .bool(true) = projection["issued"] else { return false }
        return true
    }

    public func progress() throws -> RuntimeProgress {
        try withBridge { try $0.callDecoded(17, as: RuntimeProgress.self) }
    }

    public func snapshot() throws -> RuntimeSnapshot {
        try withBridge { try makeSnapshot(Self.shellView($0)) }
    }

    private func makeSnapshot(_ measured: DecodedMeasurement<ShellView>) -> RuntimeSnapshot {
        var result = RuntimeSnapshot(revision: revision, view: measured.value)
        result.catalogSeq = measured.seq
        if case let .active(bridge) = state {
            result.query = bridge.query
        }
        result.measuredStart = measured.start
        result.measuredDuration = measured.end - measured.start
        result.measuredDecodeStart = measured.decodeStart
        result.measuredEnd = measured.end
        return result
    }

    #if DEBUG
        func retireBridgeForTesting() throws {
            switch state {
            case let .active(bridge), let .opening(bridge): bridge.retireForTesting()
            case .retired, .closed: throw CancellationError()
            }
        }
    #endif

    /// Publish browser input and its resulting view in one actor turn.
    public func browse(_ options: BrowserOptions) throws -> RuntimeSnapshot {
        try Task.checkCancellation()
        _ = try update(.object(["type": .string("browse"), "options": .from(options)]))
        return try snapshot()
    }

    public func browseAlbumCandidates(_ key: AlbumKey?) throws -> RuntimeSnapshot {
        _ = try update(.object(["type": .string("browseAlbumCandidates"), "key": key.map(JSONValue.from) ?? .null]))
        return try snapshot()
    }

    public func choosePreview(anchor: AssetKey, key: AssetKey) throws -> RuntimeSnapshot {
        try Task.checkCancellation()
        _ = try update(.object(["type": .string("choosePreview"), "anchor": .from(anchor), "key": .from(key)]))
        return try snapshot()
    }
}

public extension RustRuntime {
    func lockedEntry(_ view: ImmichLockedView, id: String) throws -> ImmichLockedEntry? {
        var offset: Int64 = 0
        while let page = try lockedPage(view, after: offset) {
            if let entry = page.entries.first(where: { $0.id == id }) {
                return entry
            }
            guard let next = page.next, next > offset else { break }
            offset = next
        }
        return nil
    }
}
