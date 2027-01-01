import SuwopShell
import SwiftUI

struct SavedSearchSection: View {
    let model: LibraryModel
    let sceneID: String
    private let saved = SavedSearches.shared
    @State private var deleting: SavedSearch?

    var body: some View {
        if !saved.searches.isEmpty {
            ScreenSection("保存した検索") {
                VStack(spacing: 0) {
                    ForEach(saved.searches) { search in
                        NavigationLink {
                            SavedSearchScreen(model: model, id: search.id, sceneID: sceneID)
                        } label: {
                            PanelRow(title: search.name, symbol: "magnifyingglass")
                        }
                        .accessibilityHint(search.phrase.title)
                        .accessibilityIdentifier("savedSearch")
                        .contextMenu {
                            Button("検索を削除", systemImage: "trash", role: .destructive) { deleting = search }
                        }
                        if search.id != saved.searches.last?.id {
                            Divider().padding(.leading, 54)
                        }
                    }
                }
                .buttonStyle(.plain)
                .panel()
                .confirmsDeletion(of: $deleting) { saved.remove($0.id) }
            }
        }
    }
}

struct SavedSearchScreen: View {
    private struct Shown: Hashable {
        let phrase: SearchPhrase
        let sort: PhotoSort
        let day: LocalDay
    }

    let model: LibraryModel
    let id: UUID
    let sceneID: String
    private let saved = SavedSearches.shared
    @State private var day = LocalDay()
    @State private var edited: SavedSearch?
    @State private var renaming = false
    @State private var name = ""
    @State private var deleting: SavedSearch?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        if let search = saved[id] {
            PhotoListScreen(model: model, title: search.name, spec: search.options(on: day), sceneID: sceneID)
                .id(Shown(phrase: search.phrase, sort: search.sort, day: day))
                .toolbar {
                    if model.choice.screen == nil {
                        ToolbarItem(placement: .primaryAction) { actions(search) }
                    }
                }
                .onReceive(LocalDay.changes) { _ in day = LocalDay() }
                .onAppear { day = LocalDay() }
                .sheet(item: $edited) { SavedSearchEditor(model: model, title: "検索の条件", search: $0) }
                .alert("検索の名前を変更", isPresented: $renaming) {
                    TextField("名前", text: $name)
                    Button("保存") { saved.save(renamed(search)) }.disabled(!renamed(search).isComplete)
                    Button("キャンセル", role: .cancel) {}
                }
                .confirmsDeletion(of: $deleting) {
                    dismiss()
                    saved.remove($0.id)
                }
        } else {
            ContentUnavailableView("この検索は削除されました", systemImage: "magnifyingglass")
        }
    }

    private func actions(_ search: SavedSearch) -> some View {
        Menu("検索の操作", systemImage: "ellipsis.circle") {
            Button("条件を変更", systemImage: "line.3.horizontal.decrease") { edited = search }
            Button("名前を変更", systemImage: "pencil") {
                name = search.name
                renaming = true
            }
            Divider()
            Button("検索を削除", systemImage: "trash", role: .destructive) { deleting = search }
        }.accessibilityIdentifier("savedSearchActions")
    }

    private func renamed(_ search: SavedSearch) -> SavedSearch {
        var next = search
        next.name = name
        return next
    }
}

private extension View {
    func confirmsDeletion(
        of search: Binding<SavedSearch?>, delete: @escaping (SavedSearch) -> Void
    ) -> some View {
        confirmationDialog(
            "保存した検索を削除しますか？",
            isPresented: Binding(get: { search.wrappedValue != nil }, set: {
                if !$0 {
                    search.wrappedValue = nil
                }
            }),
            titleVisibility: .visible,
            presenting: search.wrappedValue
        ) { search in
            Button("検索を削除", role: .destructive) { delete(search) }
        } message: { _ in Text("写真はライブラリに残ります。") }
    }
}

struct SavedSearchEditor: View {
    let model: LibraryModel
    let title: String
    @State var search: SavedSearch
    @State private var choosesConditions = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section("名前") {
                    TextField("名前", text: $search.name).accessibilityIdentifier("savedSearchName")
                }
                Section("検索する語") {
                    TextField("例：去年の夏の海", text: $search.phrase.text).accessibilityIdentifier("savedSearchWords")
                }
                Section {
                    ForEach(search.phrase.tokens) { token in
                        HStack {
                            Label(token.title, systemImage: token.symbol)
                            Spacer()
                            Button("\(token.title)の条件を外す", systemImage: "minus.circle.fill", role: .destructive) {
                                search.phrase.tokens.removeAll { $0 == token }
                            }.labelStyle(.iconOnly).buttonStyle(.borderless)
                        }
                    }
                    Button("条件を選ぶ…", systemImage: "line.3.horizontal.decrease") { choosesConditions = true }
                        .accessibilityIdentifier("chooseConditions")
                } header: { Text("条件") } footer: { Text("検索する語とそれぞれの条件に当てはまる写真を表示します。種類は、選んだもののどれかに当てはまれば表示します。") }
                Section {
                    Picker("並べ替え", selection: $search.sort) {
                        ForEach(search.phrase.sorts, id: \.self) { Text($0.title).tag($0) }
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(title).inlineTitle()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("キャンセル") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("保存") {
                        SavedSearches.shared.save(search)
                        dismiss()
                    }.disabled(!search.isComplete)
                }
            }
        }
        .onChange(of: search.phrase.sorts) { _, sorts in
            if !sorts.contains(search.sort) {
                search.sort = .newest
            }
        }
        .sheet(isPresented: $choosesConditions) {
            PhotoConditionsView(
                model: model,
                spec: search.options(on: LocalDay()),
                total: nil,
                conditions: $search.phrase.conditions,
                isFiltered: !search.phrase.conditions.isEmpty,
                clear: { search.phrase.conditions = [] },
                display: { EmptyView() }
            )
        }
        #if os(macOS)
        .frame(minWidth: 420, minHeight: 440)
        #endif
    }
}
