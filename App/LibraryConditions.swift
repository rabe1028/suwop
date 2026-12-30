import SuwopShell
import SwiftUI

struct LibraryConditionBar: View {
    let destinations: [GalleryStorageChoice]
    @Binding var browse: LibraryBrowse

    var body: some View {
        if browse.isFiltered {
            ConditionBar(chips: chips) { browse = browse.unfiltered }
        }
    }

    private var chips: [ConditionChip] {
        var chips = ConditionChip.chips(of: $browse.conditions)
        if let destination = browse.destination {
            let title = destinations.first { $0.id == destination }?.title ?? destination.provider.title
            chips.append(.init(id: "storage", title: title, symbol: "externaldrive") { browse.destination = nil })
        }
        if let match = browse.originalMatch {
            chips.append(.init(id: "originalMatch", title: match.title, symbol: "checkmark.seal") {
                browse.originalMatch = nil
            })
        }
        return chips
    }
}

struct LibraryConditionsView: View {
    @ObservedObject var model: LibraryModel
    @Binding var browse: LibraryBrowse

    var body: some View {
        PhotoConditionsView(
            model: model,
            spec: browse.options,
            total: model.gallery?.layout?.total,
            conditions: $browse.conditions,
            isFiltered: browse.isFiltered,
            clear: { browse = browse.unfiltered },
            display: {
                Section("ライブラリの表示") {
                    Picker("並べ替え", selection: $browse.sort) {
                        ForEach(PhotoSort.offered, id: \.self) { Text($0.title).tag($0) }
                    }
                    Toggle("スクリーンショットを隠す", isOn: $browse.hidesScreenshots)
                }
            }
        )
    }
}
