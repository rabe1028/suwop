import CSuwop
import Foundation

/// The Rust projection stays alive as long as a snapshot or the presenting model retains it.
public final class LibraryPresentationRevision: Sendable {
    let id: String
    private let handle: UInt64

    init() throws {
        let revision = suwop_presentation_new()
        guard revision != 0 else { throw SuwopError("写真の表示を更新できません。") }
        handle = revision
        id = String(revision)
    }

    public convenience init(fixture view: ViewModel) throws {
        try self.init()
        _ = try CoreBridge.utility(27, input: .object(["revision": .string(id), "view": .from(view)]))
    }

    deinit { suwop_presentation_drop(handle) }

    public func invalidations(since previous: LibraryPresentationRevision?) throws -> PresentationInvalidations {
        try withExtendedLifetime((self, previous)) {
            try CoreBridge.utility(26, input: .object([
                "previous": previous.map { .string($0.id) } ?? .null,
                "current": .string(id),
            ])).decode(PresentationInvalidations.self)
        }
    }
}
