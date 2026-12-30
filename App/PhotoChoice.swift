import Observation
import SwiftUI

/// The library keeps one selection, so photos are chosen on one screen at a time.
@Observable @MainActor final class PhotoChoice {
    fileprivate(set) var screen: UUID?
    /// Work that began before the selection was cleared must not add to it.
    @ObservationIgnored fileprivate(set) var cleared = 0
}

extension LibraryModel {
    func selecting(on screen: UUID) -> Binding<Bool> {
        Binding { [choice] in
            choice.screen == screen
        } set: { [weak self] selects in
            self?.choose(selects, on: screen)
        }
    }

    private func choose(_ selects: Bool, on screen: UUID) {
        guard (choice.screen == screen) != selects else { return }
        if choice.screen != nil {
            clearGallerySelection()
        }
        choice.screen = selects ? screen : nil
    }

    func clearGallerySelection() {
        choice.cleared += 1
        queueGallerySelection(["type": .string("clearGallerySelection")])
    }
}
