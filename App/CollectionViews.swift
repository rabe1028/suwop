import SuwopShell
import SwiftUI

struct CollectionBrowserView: View {
    @ObservedObject var model: LibraryModel
    let provider: Provider
    let parent: AlbumKey?
    @State private var creating = false
    @State private var renaming = false
    @State private var deleting = false
    @State private var moving = false
    @State private var title = ""
    @State private var order: [AlbumKey] = []
    @State private var ordering = false

    var node: StoredCollection?
    @State private var page: [CollectionRow] = []
    @State private var after: Int64?
    @State private var start: Int64 = 0
    @State private var hasNext = false
    private var nodes: [StoredCollection] {
        page.map(\.collection)
    }

    var body: some View {
        List {
            Section {
                Button("フォルダーを作成", systemImage: "folder.badge.plus") { title = ""
                    creating = true
                }
                .disabled(model.isBusy || (parent != nil && node?.abilities.contains(.createChild) != true))
                .accessibilityIdentifier("createCollectionFolder")
                if parent == nil || node?.abilities.contains(.reorderChildren) == true {
                    Button("コレクションの順序を変更") { order = nodes.filter { $0.kind == .album || $0.kind == .folder }.map(\.key)
                        ordering = true
                    }
                    .disabled(model.isBusy || page.count < 2)
                    .accessibilityIdentifier("reorderCollections")
                }
                if let node {
                    CollectionCapabilitiesView(model: model, node: node)
                    Button("フォルダー名を変更") { title = node.title
                        renaming = true
                    }.disabled(!node.abilities.contains(.rename) || model.isBusy)
                    Button("フォルダーを移動") { moving = true }.disabled(!node.abilities.contains(.move) || model.isBusy)
                    Button("フォルダーを削除", role: .destructive) { deleting = true }
                        .disabled(!node.abilities.contains(.delete) || model.isBusy)
                }
            }
            ForEach(nodes, id: \.key) { item in
                NavigationLink {
                    if item.kind == .folder {
                        CollectionBrowserView(model: model, provider: provider, parent: item.key, node: item)
                    } else {
                        AlbumDetailView(model: model, key: item.key, collection: item)
                    }
                } label: { Label(
                    item.title,
                    systemImage: item.kind == .folder ? "folder" : item.kind == .smart ? "gearshape.2" : item
                        .kind == .shared ? "person.2" : "rectangle.stack"
                ) }
            }
            if after != nil {
                Button("最初に戻る") { after = nil
                    start = 0
                }
            }
            if hasNext {
                Button("次のコレクション") {
                    start += Int64(nodes.dropLast().filter { $0.kind == .album || $0.kind == .folder }.count)
                    after = page.dropLast().last?.ordinal
                }
            }
            if let error = model.errorMessage {
                Text(error).foregroundStyle(.red)
            }
        }
        .task(id: "\(model.catalogSeq)-\(after ?? -1)") {
            guard let scope = model.view?.appleScope, let query = model.query else { return }
            do {
                let result = try await query.collectionPage(.init(
                    after: after,
                    limit: 101,
                    parent: parent?.albumID,
                    scope: .init(provider: provider, scope: scope)
                ))
                try Task.checkCancellation()
                page = Array(result.prefix(100))
                hasNext = result.count > 100
            } catch {
                if !Task.isCancelled {
                    model.errorMessage = error.userFacingMessage
                }
            }
        }
        .navigationTitle(node?.title ?? "フォルダーとアルバム")
        .alert("フォルダーを作成", isPresented: $creating) {
            TextField("フォルダー名", text: $title)
            Button("作成") { submit(.createFolder) }
            Button("キャンセル", role: .cancel) {}
        }
        .alert("フォルダー名を変更", isPresented: $renaming) {
            TextField("フォルダー名", text: $title)
            Button("保存") { submit(.renameFolder) }
            Button("キャンセル", role: .cancel) {}
        }
        .confirmationDialog("フォルダーと内側のアルバムを削除しますか？", isPresented: $deleting, titleVisibility: .visible) {
            Button("コレクションを削除", role: .destructive) { submit(.deleteFolder) }
        } message: { Text("子フォルダーとアルバムも削除されます。写真と動画の原本はライブラリに残ります。") }
        .sheet(isPresented: $moving) {
            if let parent {
                CollectionMoveView(model: model, key: parent)
            }
        }
        .sheet(isPresented: $ordering) {
            orderingSheet
        }
    }

    private var orderingSheet: some View {
        NavigationStack {
            List {
                ForEach(order, id: \.self) { key in
                    Text(nodes.first(where: { $0.key == key })?.title ?? "コレクション")
                }.onMove { order.move(fromOffsets: $0, toOffset: $1) }
            }
            #if os(iOS)
            .environment(\.editMode, .constant(.active))
            #endif
            .navigationTitle("コレクションの順序")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("保存") {
                    model.editCollection(
                        provider: provider,
                        edit: CollectionEdit(action: .reorderChildren, collections: order, index: start, parent: parent)
                    )
                    ordering = false
                }.disabled(model.isBusy) }
                ToolbarItem(placement: .cancellationAction) { Button("キャンセル") { ordering = false } }
            }
        }
    }

    private func submit(_ action: CollectionAction) {
        model.editCollection(
            provider: provider,
            edit: CollectionEdit(
                action: action,
                index: 0,
                key: action == .createFolder ? nil : parent,
                parent: action == .createFolder ? parent : nil,
                title: title
            )
        )
    }
}

struct CollectionMoveView: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    @Environment(\.dismiss) private var dismiss
    @State private var parent: AlbumKey?
    @State private var folders: [CollectionRow] = []
    @State private var after: Int64?
    @State private var hasNext = false

    var body: some View {
        NavigationStack {
            Form {
                Button("最上位") { parent = nil
                    after = nil
                }
                Section("移動先") {
                    ForEach(folders, id: \.collection.key) { row in
                        if row.collection.kind == .folder, row.collection.key != key {
                            Button(row.collection.title) {
                                parent = row.collection.key
                                after = nil
                            }
                        }
                    }
                    if hasNext {
                        Button("次のフォルダー") { after = folders.last?.ordinal }
                    }
                }
                .task(id: [String(model.catalogSeq), parent?.albumID ?? "", String(after ?? -1)]) {
                    guard let query = model.query else { return }
                    do {
                        let page = try await query.collectionPage(.init(
                            after: after,
                            limit: 101,
                            parent: parent?.albumID,
                            scope: .init(provider: key.provider, scope: key.scope)
                        ))
                        try Task.checkCancellation()
                        folders = Array(page.prefix(100))
                        hasNext = page.count > 100
                    } catch {
                        if !Task.isCancelled {
                            model.errorMessage = error.userFacingMessage
                        }
                    }
                }
                Text("移動先の階層と権限を再確認して保存します。自身や子フォルダーへの移動はできません。")
                Button("移動") {
                    model.editCollection(
                        provider: key.provider,
                        edit: CollectionEdit(action: .move, index: 0, key: key, parent: parent)
                    )
                    dismiss()
                }.disabled(model.isBusy)
            }.navigationTitle("フォルダーへ移動")
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("キャンセル") { dismiss() } } }
        }
    }
}

struct CollectionCapabilitiesView: View {
    @ObservedObject var model: LibraryModel
    let node: StoredCollection
    private var externalURL: URL? {
        node.externalUrl.flatMap(URL.init(string:))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let explanation = node.explanation {
                Text(explanation).font(.caption).foregroundStyle(.secondary)
            }
            if let url = externalURL {
                Link("Immich でアルバムを開く", destination: url)
            }
            if node.abilities.contains(.dateOrder) {
                Menu("撮影日時の順序") {
                    Button("古い写真から") { setOrder(.asc) }
                    Button("新しい写真から") { setOrder(.desc) }
                }.disabled(model.isBusy).accessibilityIdentifier("albumDateOrder")
            }
        }
    }

    private func setOrder(_ order: AlbumDateOrder) {
        model.editCollection(
            provider: node.key.provider,
            edit: CollectionEdit(action: .setDateOrder, index: 0, key: node.key, order: order)
        )
    }
}

struct AlbumOrderingView: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    @State private var order: [AssetKey] = []
    @State private var after: Int64?
    @State private var next: Int64?
    @State private var start: Int64 = 0
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            List {
                if after != nil {
                    Button("最初に戻る") { after = nil }
                }
                if let next {
                    Button("次の写真") { after = next }
                }
                ForEach(order, id: \.self) { key in
                    AlbumMemberLabel(model: model, key: key)
                }.onMove { order.move(fromOffsets: $0, toOffset: $1) }
            }
            #if os(iOS)
            .environment(\.editMode, .constant(.active))
            #endif
            .navigationTitle("写真の順序")
            .task(id: [model.catalogSeq, after ?? -1]) {
                order = []
                next = nil
                guard let query = model.query else { return }
                do {
                    let page = try await query.albumMembers(.init(after: after, key: key, limit: 101))
                    try Task.checkCancellation()
                    start = page.first?.ordinal ?? 0
                    order = page.prefix(100).map(\.key)
                    next = page.count > 100 ? page[98].ordinal : nil
                } catch {
                    if !Task.isCancelled {
                        model.errorMessage = error.userFacingMessage
                    }
                }
            }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("保存") {
                    model.editCollection(
                        provider: key.provider,
                        edit: CollectionEdit(action: .reorderPhotos, index: start, key: key, photos: order)
                    )
                    dismiss()
                }.disabled(model.isBusy || order.isEmpty) }
                ToolbarItem(placement: .cancellationAction) { Button("キャンセル") { dismiss() } }
            }
        }
    }
}

private struct AlbumMemberLabel: View {
    @ObservedObject var model: LibraryModel
    let key: AssetKey
    @State private var title = "写真"

    var body: some View {
        Text(title).task(id: model.catalogSeq) {
            title = await (try? model.query?.assetRecord(.init(key: key)).asset?.name) ?? "写真"
        }
    }
}
