import SuwopShell
import SwiftUI

extension FocusedValues {
    @Entry var libraryBrowse: Binding<LibraryBrowse>?
}

struct LibraryViewCommands: Commands {
    @FocusedBinding(\.libraryBrowse) private var browse

    var body: some Commands {
        CommandGroup(after: .toolbar) {
            Group {
                Menu("ライブラリの並べ替え") {
                    ForEach(PhotoSort.offered, id: \.self) { sort in
                        Toggle(sort.title, isOn: Binding { browse?.sort == sort } set: { _ in browse?.sort = sort })
                    }
                }
                ForEach([PhotoCondition.favorite, .edited, .withoutAlbum], id: \.self) { condition in
                    Toggle("\(condition.title)のみ表示", isOn: Binding {
                        browse?.conditions.contains(condition) == true
                    } set: { browse?.conditions[contains: condition] = $0 })
                }
                Toggle("スクリーンショットを隠す", isOn: Binding {
                    browse?.hidesScreenshots == true
                } set: { browse?.hidesScreenshots = $0 })
                Button("絞り込みをすべて解除") { browse = browse?.unfiltered }
                    .disabled(browse?.isFiltered != true)
            }.disabled(browse == nil)
        }
    }
}
