import Foundation
import SuwopShell

struct LibraryBrowse: Hashable {
    var conditions: [PhotoCondition] = []
    var destination: GalleryDestinationKey?
    var originalMatch: OriginalMatchFilter?
    var hidesScreenshots = false
    var sort = PhotoSort.newest
    var grouping = Grouping.all

    var isFiltered: Bool {
        !conditions.isEmpty || destination != nil || originalMatch != nil
    }

    var title: String? {
        conditions.count == 1 ? conditions[0].title : nil
    }

    var unfiltered: Self {
        Self(hidesScreenshots: hidesScreenshots, sort: sort, grouping: grouping)
    }

    /// The same photos in the usual order.
    var unordered: Self {
        Self(
            conditions: conditions,
            destination: destination,
            originalMatch: originalMatch,
            hidesScreenshots: hidesScreenshots
        )
    }

    var options: BrowserOptions {
        BrowserOptions(
            conditions: PhotoConditions(conditions, hidingScreenshots: hidesScreenshots),
            destination: destination,
            filter: .all,
            originalMatch: originalMatch,
            query: "",
            sort: sort,
            timeZone: TimeZone.current.identifier
        )
    }
}
