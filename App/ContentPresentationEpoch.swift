import Foundation
import SuwopShell

/// Native presentation cancellation only. Rust observation generations remain
/// independent; neither counter synchronizes domain state or authorizes a write.
@MainActor final class ContentPresentationEpoch {
    var independentProviders: Set<Provider>
    private var value: UInt64 = 0
    private var protectionValue: UInt64 = 0
    private var appleRevision: UInt64 = 0
    private var appleFloor: UInt64 = 0
    private var appleChanges: [AssetKey: UInt64] = [:]
    // Raster identities belong to requested images, not every changed asset.
    // A cache miss must never recreate a previously retired identity.
    private let rasterIDs = NSCache<NSString, NSNumber>()
    private var nextRaster: UInt64 = 0

    func retireApple() {
        appleRevision += 1
        appleFloor = appleRevision
        appleChanges.removeAll()
        rasterIDs.removeAllObjects()
    }

    func invalidateApple(_ keys: Set<AssetKey>) {
        guard !keys.isEmpty else { return }
        appleRevision += 1
        if appleChanges.count + keys.count > 10000 {
            // Bound retained identifiers. Never revive a retired Apple context.
            appleFloor = appleRevision
            appleChanges.removeAll(keepingCapacity: true)
        }
        for key in keys {
            appleChanges[key] = appleRevision
            rasterIDs.removeObject(forKey: key.id as NSString)
        }
    }

    func revision(for key: AssetKey) -> UInt64 {
        guard key.provider == .apple else { return 0 }
        let id = key.id as NSString
        if let stamp = rasterIDs.object(forKey: id) {
            return stamp.uint64Value
        }
        nextRaster += 1
        rasterIDs.setObject(NSNumber(value: nextRaster), forKey: id)
        return nextRaster
    }

    fileprivate func current(_ revision: UInt64, keys: [AssetKey]?) -> Bool {
        guard let keys, !keys.isEmpty else { return revision == appleRevision }
        return keys.allSatisfy { $0.provider != .apple || (appleChanges[$0] ?? appleFloor) <= revision }
    }

    private var admissionBarriers: Set<UUID> = []

    init(independentProviders: Set<Provider> = []) {
        rasterIDs.countLimit = 10000
        self.independentProviders = independentProviders
    }

    func beginWorkflow(confirmationSceneID: String? = nil) -> ContentPresentationContext {
        ContentPresentationContext(
            epoch: self,
            value: value,
            protectionValue: protectionValue,
            appleRevision: appleRevision,
            confirmationSceneID: confirmationSceneID
        )
    }

    func invalidate() {
        value += 1
    }

    /// Covers only the native-to-Rust invalidation handoff. Rust remains the
    /// authority once it has consumed the notification and fenced old scans.
    func suspendContentAdmission() -> UUID {
        let token = UUID()
        admissionBarriers.insert(token)
        invalidate()
        return token
    }

    func resumeContentAdmission(_ token: UUID) {
        guard admissionBarriers.remove(token) != nil else { return }
        // A context captured while admission was suspended must never revive.
        invalidate()
    }

    func invalidateProtection() {
        protectionValue += 1
    }

    fileprivate func matches(_ captured: UInt64) -> Bool {
        admissionBarriers.isEmpty && value == captured
    }

    fileprivate func matchesProtection(_ captured: UInt64) -> Bool {
        protectionValue == captured
    }
}

/// Capture once before a user command's first async step; reuse through every
/// effect. A delayed effect must never obtain a new context when it arrives.
@MainActor struct ContentPresentationContext {
    fileprivate let epoch: ContentPresentationEpoch
    fileprivate let value: UInt64
    fileprivate let protectionValue: UInt64
    fileprivate let appleRevision: UInt64
    let confirmationSceneID: String?

    func belongs(to epoch: ContentPresentationEpoch) -> Bool {
        self.epoch === epoch
    }

    func requireOwner(_ epoch: ContentPresentationEpoch) throws {
        guard belongs(to: epoch) else { throw CancellationError() }
    }

    func permits(sourceKeys: [AssetKey]? = nil) -> Bool {
        guard epoch.matchesProtection(protectionValue),
              epoch.current(appleRevision, keys: sourceKeys) else { return false }
        return epoch.matches(value) || !affectedByContentChange(sourceKeys: sourceKeys)
    }

    func affectedByContentChange(sourceKeys: [AssetKey]?) -> Bool {
        guard let sourceKeys, !sourceKeys.isEmpty else { return true }
        return !sourceKeys.allSatisfy { epoch.independentProviders.contains($0.provider) }
    }

    /// Completion facts from an already submitted native transaction may outlive
    /// ordinary catalog invalidation, but never protection/scene revocation.
    func requireProtectionCurrent() throws {
        guard epoch.matchesProtection(protectionValue) else { throw CancellationError() }
    }

    /// Only known unrelated library deltas may pass. A global barrier,
    /// protection reset, unverified delta or change to any target still stops submission.
    func requireAppleTrashCurrent(_ keys: [AssetKey]) throws {
        guard !keys.isEmpty, keys.allSatisfy({ $0.provider == .apple }),
              epoch.matches(value), epoch.matchesProtection(protectionValue),
              epoch.current(appleRevision, keys: keys) else { throw CancellationError() }
    }

    func requireCurrent(sourceKeys: [AssetKey]? = nil) throws {
        guard permits(sourceKeys: sourceKeys) else { throw CancellationError() }
    }
}
