import Observation

@Observable @MainActor final class PhotoChoice {
    /// Work that began before the selection was cleared must not add to it.
    @ObservationIgnored fileprivate(set) var cleared = 0
}

extension LibraryModel {
    func clearGallerySelection() {
        choice.cleared += 1
        queueGallerySelection(["type": .string("clearGallerySelection")])
    }
}
