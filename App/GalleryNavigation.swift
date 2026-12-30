import Foundation
import SuwopShell

@Observable @MainActor final class GalleryNavigation {
    struct Destination: Equatable {
        let cursor: Cursor
        /// The grouping that goes there with the photo at the top. Nil brings it into sight in any grouping.
        let grouping: Grouping?

        var atTop: Bool {
            grouping != nil
        }

        static func == (one: Self, other: Self) -> Bool {
            one.cursor.id == other.cursor.id && one.grouping == other.grouping
        }
    }

    private(set) var destination: Destination?
    private(set) var day: Date?
    @ObservationIgnored private(set) var first: Cursor?

    func reveal(_ cursor: Cursor) {
        destination = Destination(cursor: cursor, grouping: nil)
    }

    func jump(to cursor: Cursor, in grouping: Grouping) {
        destination = Destination(cursor: cursor, grouping: grouping)
    }

    func `continue`(in grouping: Grouping) {
        if let cursor = destination.flatMap({ $0.atTop ? $0.cursor : nil }) ?? first {
            jump(to: cursor, in: grouping)
        }
    }

    /// The grid that is being replaced leaves the destination to the one that follows.
    func destination(for window: PhotoWindow) -> Destination? {
        destination.flatMap { [nil, window.grouping].contains($0.grouping) ? $0 : nil }
    }

    func arrived() {
        destination = nil
    }

    /// Nil stands for the start of the photos.
    func passed(_ cursor: Cursor?, showsDay: Bool) {
        first = cursor
        let instant = showsDay ? cursor?.instant : nil
        let next = instant.map { Calendar.current.startOfDay(for: Date(timeIntervalSince1970: $0)) }
        if day != next {
            day = next
        }
    }
}

struct PhotoArrival: Equatable {
    let destination: GalleryNavigation.Destination?
    let window: ObjectIdentifier
    let layout: Int64?

    @MainActor init(_ navigation: GalleryNavigation?, window: PhotoWindow) {
        destination = navigation?.destination(for: window)
        self.window = ObjectIdentifier(window)
        layout = window.layout?.seq
    }
}
