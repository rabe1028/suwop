import Foundation

/// Nearby coordinates share a cell, and only its center is sent out, never the place of a photo.
public struct PlaceCell: Hashable, Sendable {
    private static let perDegree = 200.0
    private static let fullTurn = 72000
    private let row: Int
    private let column: Int

    public init?(latitude: Double, longitude: Double) {
        guard (-90 ... 90).contains(latitude), (-180 ... 180).contains(longitude) else { return nil }
        row = Int((latitude * Self.perDegree).rounded())
        let column = Int((longitude * Self.perDegree).rounded())
        self.column = column == -Self.fullTurn / 2 ? Self.fullTurn / 2 : column
    }

    public var latitude: Double {
        Double(row) / Self.perDegree
    }

    public var longitude: Double {
        Double(column) / Self.perDegree
    }
}

public struct MapPlace: Equatable, Sendable {
    public var countryCode: String?
    public var country: String?
    public var administrativeArea: String?
    public var city: String?
    public var district: String?
    public var water: String?

    public init(
        countryCode: String? = nil,
        country: String? = nil,
        administrativeArea: String? = nil,
        city: String? = nil,
        district: String? = nil,
        water: String? = nil
    ) {
        self.countryCode = countryCode
        self.country = country
        self.administrativeArea = administrativeArea
        self.city = city
        self.district = district
        self.water = water
    }

    public var isEmpty: Bool {
        self == MapPlace()
    }
}

public enum PlaceNameError: UserFacingError, Equatable {
    case notStarted
    case limited(retryAfter: Duration)
    case unavailable

    public var errorDescription: String? {
        switch self {
        case .notStarted: "撮影地名の取得は開始されていません。"
        case .limited: "撮影地名の取得が混み合っています。しばらくしてから再開してください。"
        case .unavailable: "撮影地名を取得できません。"
        }
    }
}

public struct PlacePace: Sendable {
    public let interval: Duration
    public let firstPause: Duration
    public let longestPause: Duration
    public let attempts: Int

    /// The system has reported a limit of 50 requests in 60 seconds, shared by the whole app.
    public init(
        interval: Duration = .milliseconds(1500),
        firstPause: Duration = .seconds(60),
        longestPause: Duration = .seconds(900),
        attempts: Int = 2
    ) {
        self.interval = interval
        self.firstPause = firstPause
        self.longestPause = longestPause
        self.attempts = attempts
    }

    func pause(afterRefusals count: Int) -> Duration {
        min(longestPause, firstPause * (1 << min(max(count - 1, 0), 16)))
    }
}

public struct PlaceClock: Sendable {
    let now: @Sendable () -> Duration
    let sleep: @Sendable (Duration) async throws -> Void

    public init(
        now: @escaping @Sendable () -> Duration,
        sleep: @escaping @Sendable (Duration) async throws -> Void
    ) {
        self.now = now
        self.sleep = sleep
    }

    public static var system: PlaceClock {
        let start = ContinuousClock.now
        return PlaceClock(now: { ContinuousClock.now - start }, sleep: { try await Task.sleep(for: $0) })
    }
}

/// Sends coordinates to Apple only between `start()` and `stop()`, which belong to an explicit choice of the user.
public actor PlaceNameLookup {
    public struct Refused: Error {
        public init() {}
    }

    public typealias Find = @Sendable (PlaceCell) async throws -> MapPlace?
    public typealias Confirm = @Sendable () async throws -> Void

    private let pace: PlacePace
    private let clock: PlaceClock
    private let remembered: Int
    private let find: Find
    private var session: UUID?
    private var requests: [UUID: Task<MapPlace?, any Error>] = [:]
    private var names: [PlaceCell: MapPlace?] = [:]
    private var order: [PlaceCell] = []
    private var nextTurn: Duration = .zero
    private var pausedUntil: Duration = .zero
    private var refusals = 0

    public init(
        pace: PlacePace = PlacePace(),
        clock: PlaceClock = .system,
        remembered: Int = 1000,
        find: @escaping Find
    ) {
        self.pace = pace
        self.clock = clock
        self.remembered = remembered
        self.find = find
    }

    public func start() {
        session = session ?? UUID()
    }

    public func stop() {
        session = nil
        requests.values.forEach { $0.cancel() }
    }

    /// Nil means that the place has no name. Nothing is sent when `confirming` throws, and its error is passed on.
    public func name(of cell: PlaceCell, confirming: @escaping Confirm = {}) async throws -> MapPlace? {
        guard let session else { throw PlaceNameError.notStarted }
        let id = UUID()
        let request = Task { try await look(at: cell, in: session, confirming: confirming) }
        requests[id] = request
        defer { requests[id] = nil }
        return try await withTaskCancellationHandler {
            try await request.value
        } onCancel: {
            request.cancel()
        }
    }

    private func look(
        at cell: PlaceCell, in session: UUID, confirming: Confirm
    ) async throws -> MapPlace? {
        for _ in 0 ..< max(1, pace.attempts) {
            if let known = names[cell] {
                return known
            }
            try await waitForTurn()
            try checkRunning(session)
            if let known = names[cell] {
                return known
            }
            try await confirming()
            try checkRunning(session)
            do {
                let name = try await find(cell)
                try checkRunning(session)
                refusals = 0
                remember(name, for: cell)
                return name
            } catch is Refused {
                try checkRunning(session)
                refusals += 1
                pausedUntil = clock.now() + pace.pause(afterRefusals: refusals)
            } catch {
                try checkRunning(session)
                throw PlaceNameError.unavailable
            }
        }
        throw PlaceNameError.limited(retryAfter: max(.zero, pausedUntil - clock.now()))
    }

    private func waitForTurn() async throws {
        repeat {
            let now = clock.now()
            let turn = max(now, nextTurn, pausedUntil)
            nextTurn = turn + pace.interval
            if turn > now {
                try await clock.sleep(turn - now)
            }
        } while clock.now() < pausedUntil
    }

    private func checkRunning(_ session: UUID) throws {
        try Task.checkCancellation()
        guard self.session == session else { throw CancellationError() }
    }

    private func remember(_ name: MapPlace?, for cell: PlaceCell) {
        if names.updateValue(name, forKey: cell) == nil {
            order.append(cell)
        }
        if order.count > remembered {
            names.removeValue(forKey: order.removeFirst())
        }
    }
}
