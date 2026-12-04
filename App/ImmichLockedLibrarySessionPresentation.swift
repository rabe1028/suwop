import SuwopShell

extension ImmichLockedLibrarySession {
    func view(for sceneID: String) -> ImmichLockedView? {
        guard !shielded, phases[sceneID] == .active, ownerSceneID == sceneID,
              projection?.state == .open, projection?.sceneID == sceneID,
              expectedGrantID != nil, projection?.grantID == expectedGrantID
        else { return nil }
        return projection
    }

    func isConnecting(in sceneID: String) -> Bool {
        ownerSceneID == sceneID && connecting
    }
}
