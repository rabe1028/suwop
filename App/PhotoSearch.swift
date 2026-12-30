import Combine
import Foundation
import Observation
import SuwopShell

@Observable @MainActor final class PhotoSearch {
    struct Request: Hashable {
        let text: String
        let day: LocalDay
        let catalog: ObjectIdentifier?
        let attempt: Int
    }

    struct Answer {
        let request: Request
        let spec: BrowserOptions
        var outline: SearchOutlineReply
        let window: PhotoWindow?
    }

    var typed = ""
    private var attempt = 0
    private var day = LocalDay()
    private(set) var answer: Answer?
    private(set) var failure: String?
    private(set) var related: [PhotoTile] = []
    private(set) var relating = false
    private(set) var relatedFailure: String?
    private(set) var recent = RecentSearches()
    private var relatedRequest: Request?
    @ObservationIgnored private var outlined = ContinuousClock.now

    var text: String {
        typed.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Photos close to an earlier search stay in sight until the next ones are found.
    var relatedIsCurrent: Bool {
        relatedRequest == answer?.request
    }

    func request(for library: LibraryModel) -> Request {
        Request(text: text, day: day, catalog: library.query.map(ObjectIdentifier.init), attempt: attempt)
    }

    /// "昨日" is another day after midnight, and in another time zone.
    func followDay(_ today: LocalDay = LocalDay()) {
        if day != today {
            day = today
        }
    }

    func retry() {
        attempt += 1
    }

    /// A tab that appears again asks the same question, whose answer still follows the catalog.
    func answer(_ request: Request, library: LibraryModel) async {
        guard let query = library.query else {
            clear()
            return
        }
        guard answer?.request != request else {
            failure = answer?.window?.failure
            return
        }
        if !request.text.isEmpty, await !paused(for: .milliseconds(80)) {
            return
        }
        let spec = Self.options(request)
        let window = request.text.isEmpty ? nil : library.makeWindow(.init(grouping: .all, spec: spec), reader: query)
        do {
            async let outline = query.searchOutline(.init(spec: spec))
            await window?.open()
            let next = try await Answer(request: request, spec: spec, outline: outline, window: window)
            try Task.checkCancellation()
            show(next)
        } catch {
            window?.close()
            if !Task.isCancelled {
                failure = error.userFacingMessage
            }
        }
    }

    private func show(_ next: Answer) {
        answer?.window?.close()
        answer = next
        failure = next.window?.failure
        outlined = .now
        if next.outline.content.isEmpty {
            forgetRelated()
        }
    }

    /// The window follows the catalog by itself. Counts and covers of the outline are read again here.
    func refreshOutline(library: LibraryModel) async {
        guard let query = library.query, let current = answer else { return }
        guard await paused(until: outlined.advanced(by: .seconds(1))) else { return }
        guard let outline = try? await query.searchOutline(.init(spec: current.spec)),
              !Task.isCancelled, answer?.request == current.request else { return }
        answer?.outline = outline
        outlined = .now
    }

    func refreshRelated(library: LibraryModel) async {
        guard let query = library.query, !related.isEmpty, let request = relatedRequest else { return }
        let listed = try? await Self.listed(related, for: Self.options(request), in: query)
        if !Task.isCancelled, relatedRequest == request {
            related = listed ?? []
            relatedRequest = listed == nil ? nil : request
        }
    }

    func relate(using semantic: SemanticSearchModel?) async {
        guard let answer, let semantic, semantic.canSearch, !answer.outline.content.isEmpty else {
            relating = false
            if !relatedIsCurrent {
                forgetRelated()
            }
            return
        }
        guard relatedRequest != answer.request else {
            relating = false
            return
        }
        relating = true
        guard await paused(for: .milliseconds(250)) else { return }
        do {
            guard let library = semantic.library else { throw CancellationError() }
            let found = try await Self.photos(in: library, matching: answer.spec) {
                try await semantic.similar(to: answer.outline.content, within: answer.spec)
            }
            try Task.checkCancellation()
            related = found
            relatedFailure = nil
        } catch {
            guard !Task.isCancelled else { return }
            guard !(error is CancellationError) else { return forgetRelated() }
            related = []
            relatedFailure = error.userFacingMessage
        }
        relatedRequest = answer.request
        relating = false
    }

    /// Photos can be hidden while the question is answered.
    static func photos(
        in library: LibraryModel, matching spec: BrowserOptions, asking: () async throws -> [SemanticHit]
    ) async throws -> [PhotoTile] {
        var seq = library.catalogSeq
        var found = try await distinctPhotos(asking())
        while seq != library.catalogSeq, !found.isEmpty {
            seq = library.catalogSeq
            guard let query = library.query else { throw CancellationError() }
            found = try await listed(found, for: spec, in: query)
        }
        return found
    }

    private static func listed(
        _ photos: [PhotoTile], for spec: BrowserOptions, in query: LibraryQuery
    ) async throws -> [PhotoTile] {
        let tiles = try await query.tiles(.init(ids: photos.map(\.id), spec: spec)).tiles
        let current = Dictionary(tiles.map { ($0.id, $0) }) { first, _ in first }
        return photos.compactMap { current[$0.id] }
    }

    private func forgetRelated() {
        related = []
        relatedRequest = nil
        relatedFailure = nil
        relating = false
    }

    private func clear() {
        answer?.window?.close()
        answer = nil
        failure = nil
        forgetRelated()
    }

    func remember() {
        recent.add(text)
    }

    func forgetRecent() {
        recent.removeAll()
    }

    func narrow(by phrase: String) {
        typed = text.isEmpty ? phrase : "\(text) \(phrase)"
    }

    private static func options(_ request: Request) -> BrowserOptions {
        BrowserOptions(
            filter: .all,
            query: request.text,
            referenceDay: request.day.number,
            sort: .newest,
            timeZone: request.day.zone
        )
    }

    /// The copies of one photo are compared separately but shown once.
    static func distinctPhotos(_ hits: [SemanticHit]) -> [PhotoTile] {
        var shown = Set<Int64>()
        let photos = hits.map(\.tile).filter { shown.insert($0.id).inserted }
        return Array(photos.prefix(60))
    }

    private func paused(for duration: Duration) async -> Bool {
        await paused(until: .now.advanced(by: duration))
    }

    private func paused(until instant: ContinuousClock.Instant) async -> Bool {
        try? await Task.sleep(until: instant, clock: .continuous)
        return !Task.isCancelled
    }
}

struct LocalDay: Hashable {
    let number: Int64
    let zone: String

    init(of date: Date = Date(), in zone: TimeZone = .current) {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let parts = calendar.dateComponents([.year, .month, .day], from: date)
        number = Int64((parts.year ?? 1) * 10000 + (parts.month ?? 1) * 100 + (parts.day ?? 1))
        self.zone = zone.identifier
    }

    @MainActor static let changes = NotificationCenter.default.publisher(for: .NSCalendarDayChanged)
        .merge(with: NotificationCenter.default.publisher(for: .NSSystemTimeZoneDidChange))
        .receive(on: DispatchQueue.main)
}

struct RecentSearches {
    private static let key = "recentPhotoSearches"
    private static let most = 8
    private(set) var texts = UserDefaults.standard.stringArray(forKey: Self.key) ?? []

    mutating func add(_ text: String) {
        guard !text.isEmpty else { return }
        save([text] + texts.filter { $0 != text })
    }

    mutating func removeAll() {
        save([])
    }

    private mutating func save(_ next: [String]) {
        texts = Array(next.prefix(Self.most))
        UserDefaults.standard.set(texts, forKey: Self.key)
    }
}
