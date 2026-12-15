import SuwopShell

extension LibraryModel {
    var pendingAppleCount: Int64 {
        libraryInfo?.pendingAppleCount ?? 0
    }

    var appleVisibilityOperations: [AppleVisibilitySummary] {
        history[.appleVisibility]?.compactMap(\.visibility) ?? []
    }

    var appleVisibilityHideKeys: [AssetKey] {
        detail?.appleHideKeys ?? []
    }

    var importHistory: [ImportJournal] {
        history[.import]?.compactMap {
            if case let .import(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    var metadataHistory: [MetadataRecord] {
        history[.metadata]?.compactMap {
            if case let .metadata(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    var pendingAppleTrashOperations: [AppleTrashSummary] {
        history[.appleTrash]?.compactMap {
            if case let .appleTrash(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    var pendingTrashOperations: [TrashOperation] {
        history[.trash]?.compactMap {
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

    var body: some View {
        if model.history.pages[family]?.after != nil {
            Button("最新の記録") { load(nil) }
        }
        if let next = model.history.pages[family]?.window.next {
            Button("次の記録") { load(next) }
        }
    }

    private func load(_ cursor: Int64?) {
        Task { await model.readHistory(family, after: cursor) }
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
