import Foundation
import SuwopShell

/// Every window can show another photo, so each viewer has a description of its own.
/// All of them are withdrawn together when the access to the library changes.
@MainActor struct PhotoDetails {
    private struct Description {
        let viewer: ObjectIdentifier
        let detail: SuwopShell.PhotoInfo
    }

    /// The latest one comes first, since two windows can show the same photo.
    private var described: [Description] = []
    private(set) var awaitsAppleCheck = false
    /// Counts the checks after which withdrawn descriptions can be read again.
    private(set) var checks = 0

    subscript(viewer: ViewerPhotos) -> SuwopShell.PhotoInfo? {
        get { described.first { $0.viewer == ObjectIdentifier(viewer) }?.detail }
        set {
            described.removeAll { $0.viewer == ObjectIdentifier(viewer) }
            if let newValue {
                described.insert(Description(viewer: ObjectIdentifier(viewer), detail: newValue), at: 0)
            }
        }
    }

    func first(where matches: (SuwopShell.PhotoInfo) -> Bool) -> SuwopShell.PhotoInfo? {
        described.first { matches($0.detail) }?.detail
    }

    func hideKeys(in selection: Set<AssetKey>) -> [AssetKey] {
        first { !selection.isDisjoint(with: $0.appleHideKeys) }?.appleHideKeys.filter(selection.contains) ?? []
    }

    mutating func withdraw() {
        described = []
    }

    mutating func withdrawApple() {
        let others = described.filter { !$0.detail.members.contains { $0.key.provider == .apple } }
        awaitsAppleCheck = awaitsAppleCheck || others.count != described.count
        described = others
    }

    mutating func appleWasChecked() {
        awaitsAppleCheck = false
        checks += 1
    }
}

extension SuwopShell.PhotoInfo {
    var photo: UnifiedPhoto {
        UnifiedPhoto(assets: members, presence: presence)
    }

    func shares(_ keys: Set<AssetKey>) -> Bool {
        members.contains { keys.contains($0.key) }
    }
}
