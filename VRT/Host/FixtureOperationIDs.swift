import Foundation

@MainActor extension LibraryModel {
    /// Screens show these IDs, so two captures of one flow must number their operations alike.
    func numberOperationsInOrder() {
        var last: UInt32 = 0
        let next: @MainActor () -> String = {
            last += 1
            return String(format: "%08X-0000-4000-8000-000000000000", last)
        }
        makeOperationID = next
        immichArchive.makeOperationID = next
        immichLocked.visibility.makeOperationID = next
    }
}
