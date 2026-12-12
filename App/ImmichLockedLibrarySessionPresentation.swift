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
