import SuwopShell

extension LibraryModel {
    var pendingAppleCount: Int64 {
        libraryInfo?.pendingAppleCount ?? 0
    }

    var appleVisibilityOperations: [AppleVisibilitySummary] {
        histories[.appleVisibility]?.compactMap(\.visibility) ?? []
    }

    var appleVisibilityHideKeys: [AssetKey] {
        detail?.appleHideKeys ?? []
    }

    var importHistory: [ImportJournal] {
        histories[.import]?.compactMap {
            if case let .import(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    var metadataHistory: [MetadataRecord] {
        histories[.metadata]?.compactMap {
            if case let .metadata(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    var pendingAppleTrashOperations: [AppleTrashOperation] {
        histories[.appleTrash]?.compactMap {
            if case let .appleTrash(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    var pendingTrashOperations: [TrashOperation] {
        histories[.trash]?.compactMap {
            if case let .trash(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }
}

import SwiftUI

struct HistoryNavigation: View {
    @ObservedObject var model: LibraryModel
    let family: HistoryFamily
    @State private var after: Int64?

    var body: some View {
        HStack {
            if after != nil {
                Button("最新の記録") { after = nil }
            }
            if let rows = model.histories[family], rows.count == 25 {
                Button("次の記録") { after = rows.last?.ordinal }
            }
        }
        .task(id: "\(model.catalogSeq)|\(after ?? -1)") {
            await model.readHistory(family, after: after)
        }
    }
}

struct PrivateHistoryNavigation: View {
    let older: Bool
    let next: Int64?
    let load: (Int64?) -> Void

    var body: some View {
        if older {
            Button("最新の記録") { load(nil) }
        }
        if let next {
            Button("次の記録") { load(next) }
        }
    }

    static func event(_ family: String, after: Int64?) -> [String: JSONValue] {
        [
            "type": .string("browseHistory"),
            "family": .string(family),
            "after": after.map { .number(Double($0)) } ?? .null,
        ]
    }
}
