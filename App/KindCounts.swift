import Foundation
import Observation
import SuwopShell
import SwiftUI

/// How many photos of each kind there are to choose from.
@Observable @MainActor final class KindCounts {
    struct Question: Equatable {
        let photos: Data?
        let query: ObjectIdentifier?
        let seq: Int64

        init(_ spec: BrowserOptions, reader: LibraryQuery?, seq: Int64) {
            photos = spec.photosAskedFor
            query = reader.map(ObjectIdentifier.init)
            self.seq = seq
        }
    }

    private(set) var kinds: [MediaKindCount] = []
    @ObservationIgnored private var answered: (question: Question, at: ContinuousClock.Instant)?

    /// The catalog can change many times a second while it is read. Another choice is counted at once.
    func follow(_ question: Question, spec: BrowserOptions, reader: LibraryQuery?) async {
        if let answered, answered.question.photos == question.photos, answered.question.query == question.query {
            try? await Task.sleep(until: answered.at.advanced(by: .seconds(1)), clock: .continuous)
        }
        guard !Task.isCancelled, let reply = try? await reader?.mediaKinds(.init(spec: spec)),
              !Task.isCancelled else { return }
        answered = (question, .now)
        kinds = reply.kinds
    }

    /// A chosen kind stays among the choices without photos, so that it can be left again.
    func offered(with chosen: [MediaKind]) -> [MediaKindCount] {
        kinds + chosen.filter { kind in !kinds.contains { $0.kind == kind } }.map { MediaKindCount(count: 0, kind: $0) }
    }
}

struct KindCounting: ViewModifier {
    @ObservedObject var model: LibraryModel
    let counts: KindCounts
    let spec: BrowserOptions

    func body(content: Content) -> some View {
        let question = KindCounts.Question(spec, reader: model.query, seq: model.catalogSeq)
        content.task(id: question) {
            await counts.follow(question, spec: spec, reader: model.query)
        }
    }
}

extension BrowserOptions {
    /// Equal for the same photos in another order.
    var photosAskedFor: Data? {
        var spec = self
        spec.sort = .newest
        spec.albumOrder = nil
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return try? encoder.encode(spec)
    }
}
