import Foundation
import Observation
import SuwopShell

extension ImmichLockedLibrarySession {
    func view(for sceneID: String) -> ImmichLockedView? {
        guard !shielded, phases[sceneID] == .active, ownerSceneID == sceneID else { return nil }
        return projection
    }

    func isConnecting(in sceneID: String) -> Bool {
        ownerSceneID == sceneID && connecting
    }
}

extension RustRuntime {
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

@MainActor @Observable final class LockedListing {
    private(set) var page: LockedPage?
    private(set) var offset: Int64 = 0
    private(set) var failure: String?
    private var task: Task<Void, Never>?

    func clear() {
        task?.cancel()
        page = nil
        failure = nil
        offset = 0
    }

    func load(_ view: ImmichLockedView, runtime: RustRuntime, after: Int64) {
        task?.cancel()
        offset = after
        task = Task {
            do {
                let rows = try await runtime.lockedPage(view, after: after)
                try Task.checkCancellation()
                page = rows
                failure = nil
            } catch {
                if !Task.isCancelled {
                    page = nil
                    failure = error.userFacingMessage
                }
            }
        }
    }
}
