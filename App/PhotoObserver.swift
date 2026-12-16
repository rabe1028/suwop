import Foundation
import Photos

final class PhotoObserver: NSObject, PHPhotoLibraryChangeObserver, PHPhotoLibraryPersistentChangesObserver, Sendable {
    let changed: @MainActor @Sendable (Bool) -> Void

    init(changed: @escaping @MainActor @Sendable (Bool) -> Void) {
        self.changed = changed
    }

    func photoLibraryDidChange(_ changeInstance: PHChange) {
        // Limited membership can change independently of persistent history.
        Task { @MainActor in changed(true) }
    }

    func photoLibraryPersistentChangesDidUpdate(_ photoLibrary: PHPhotoLibrary) {
        Task { @MainActor in changed(true) }
    }
}

/// Keeps PhotoKit observation outside the initial permission request. Registration
/// can raise a system prompt while read/write access is still undetermined.
@MainActor final class PhotoObserverRegistration {
    static func initialLibraryAuthorization() -> PHAuthorizationStatus {
        #if SUWOP_GALLERY_PERFORMANCE || SUWOP_HOST_LOGIC
            // These fixtures supply the library state without opening the system Photos library.
            .notDetermined
        #else
            PHPhotoLibrary.authorizationStatus(for: .readWrite)
        #endif
    }

    private struct Active: Sendable {
        let id: UUID
        let authorization: PHAuthorizationStatus
        let observer: PhotoObserver

        func unregister() {
            if authorization == .authorized {
                PHPhotoLibrary.shared().unregisterPersistentChangesObserver(observer)
            } else {
                PHPhotoLibrary.shared().unregisterChangeObserver(observer)
            }
        }
    }

    private weak var model: LibraryModel?
    private var active: Active?

    #if SUWOP_VRT || SUWOP_NATIVE_ACCEPTANCE
        private var recordChange: (@MainActor (Bool) -> Void)?

        convenience init(model: LibraryModel, recordChange: @escaping @MainActor (Bool) -> Void) {
            self.init(model: model)
            self.recordChange = recordChange
        }
    #endif

    init(model: LibraryModel) {
        self.model = model
        synchronize(for: PHPhotoLibrary.authorizationStatus(for: .readWrite))
    }

    deinit {
        if let active {
            active.unregister()
        }
    }

    func synchronize(for authorization: PHAuthorizationStatus) {
        guard active?.authorization != authorization else { return }
        if let retired = active {
            active = nil
            retired.unregister()
        }
        guard authorization == .authorized || authorization == .limited else { return }
        let id = UUID()
        let observer = PhotoObserver { [weak self] assetsChanged in
            self?.receive(assetsChanged, from: id)
        }
        active = Active(id: id, authorization: authorization, observer: observer)
        if authorization == .authorized {
            PHPhotoLibrary.shared().register(observer as PHPhotoLibraryPersistentChangesObserver)
        } else {
            PHPhotoLibrary.shared().register(observer as PHPhotoLibraryChangeObserver)
        }
    }

    func synchronizeAfterScan(previousAuthorization: PHAuthorizationStatus) -> PHAuthorizationStatus? {
        let current = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        // The permission dialog can resolve without a scene activation. A later
        // change must pass through the normal invalidation before retiring the observer.
        if previousAuthorization != .notDetermined, current != previousAuthorization {
            model?.reconcileAppleAuthorization(current)
        }
        synchronize(for: current)
        return previousAuthorization == .notDetermined ? current : nil
    }

    private func receive(_ assetsChanged: Bool, from id: UUID) {
        guard let active, active.id == id else { return }
        let current = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        guard current == active.authorization else {
            model?.reconcileAppleAuthorization(current)
            synchronize(for: current)
            return
        }
        #if SUWOP_VRT || SUWOP_NATIVE_ACCEPTANCE
            recordChange?(assetsChanged)
        #endif
        model?.photoLibraryChanged(assetsChanged: assetsChanged, authorization: current)
    }
}

/// The first outstanding signal owns the deadline. A read started before a
/// later notice cannot clear that notice, even if its callback arrives last.
@MainActor final class AppleNoticeDeadline {
    private(set) var latest: UInt64 = 0
    private var timeout: Task<Void, Never>?

    func received(after delay: Duration = .seconds(2), expire: @escaping @MainActor () -> Void) {
        latest += 1
        guard timeout == nil else { return }
        timeout = Task { [weak self] in
            do { try await Task.sleep(for: delay) } catch { return }
            guard let self, !Task.isCancelled else { return }
            timeout = nil
            expire()
        }
    }

    func complete(through notice: UInt64) {
        if notice == latest {
            reset()
        }
    }

    func reset() {
        timeout?.cancel()
        timeout = nil
    }
}
