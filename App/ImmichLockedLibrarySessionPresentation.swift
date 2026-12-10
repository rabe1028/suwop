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
