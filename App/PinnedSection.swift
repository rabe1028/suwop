import SuwopShell
import SwiftUI

struct PinnedSection: View {
    private struct Reading: Equatable {
        let catalog: Int64
        let pins: Pins
    }

    @ObservedObject var model: LibraryModel
    let sceneID: String
    @AppStorage(Pins.storageKey) private var pins = Pins()
    @State private var items = PinnedItems()
    @State private var editing = false

    private var shown: [Pin] {
        pins.items.filter { title($0) != nil }
    }

    var body: some View {
        ScreenSection(title: "ピン留め") {
            if !pins.items.isEmpty {
                Button("編集") { editing = true }.accessibilityIdentifier("editPins")
            }
        } content: {
            if shown.isEmpty {
                Text(hint).font(.subheadline).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 12) {
                        ForEach(shown, id: \.self) { card($0).frame(width: 150) }
                    }.scrollTargetLayout()
                }
                .scrollIndicators(.hidden)
                .scrollTargetBehavior(.viewAligned)
                .scrollClipDisabled()
            }
        }
        .task(id: Reading(catalog: model.catalogSeq, pins: pins)) {
            await model.reading { query in
                let read = try await PinnedItems.read(query, pins)
                try Task.checkCancellation()
                items = read
                if !read.gone.isEmpty {
                    pins.remove(read.gone)
                }
            }
        }
        .sheet(isPresented: $editing) { PinsEditor(pins: $pins, shown: shown, title: title) }
    }

    private var hint: String {
        #if os(macOS)
            "アルバム、人物、種類を右クリックして「ピン留め」を選ぶと、ここに並びます。"
        #else
            "アルバム、人物、種類を長押しして「ピン留め」を選ぶと、ここに並びます。"
        #endif
    }

    private func title(_ pin: Pin) -> String? {
        switch pin {
        case let .album(key): items.albums[key]?.title
        case let .person(key): items.people[key]?.title
        case let .kind(filter): kind(filter)?.filter.title
        }
    }

    private func kind(_ filter: PhotoFilter) -> SearchKind? {
        model.countedKinds.first { $0.filter == filter }
    }

    @ViewBuilder private func card(_ pin: Pin) -> some View {
        switch pin {
        case let .album(key):
            if let album = items.albums[key] {
                AlbumCard(model: model, album: album)
            }
        case let .person(key):
            if let person = items.people[key] {
                PersonCard(model: model, person: person, sceneID: sceneID)
            }
        case let .kind(filter):
            if let kind = kind(filter) {
                KindLink(model: model, kind: kind, sceneID: sceneID) { KindCard(kind: kind) }
            }
        }
    }
}

private struct KindCard: View {
    let kind: SearchKind

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            PhotoPlaceholder()
                .overlay { Image(systemName: kind.filter.symbol).font(.largeTitle).foregroundStyle(.tint) }
                .aspectRatio(1, contentMode: .fit)
                .clipShape(.rect(cornerRadius: 12))
                .accessibilityHidden(true)
            Text(kind.filter.title).font(.subheadline.weight(.semibold)).lineLimit(2)
            Text("\(kind.count.formatted()) 枚").font(.caption).foregroundStyle(.secondary)
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

private struct PinsEditor: View {
    @Binding var pins: Pins
    let shown: [Pin]
    let title: (Pin) -> String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(shown, id: \.self, content: row)
                        .onMove { source, destination in
                            var order = shown
                            order.move(fromOffsets: source, toOffset: destination)
                            pins.reorder(order)
                        }
                } footer: {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("見られる写真がない項目は表示しません。また見られるようになると、元の位置に戻ります。")
                        if pins.isFull {
                            Text("\(Pins.most) 件までピン留めできます。見えない項目も数に入ります。")
                        }
                    }
                }
                Button("すべてのピン留めを外す", role: .destructive) {
                    pins.removeAll()
                    dismiss()
                }.accessibilityIdentifier("removeAllPins")
            }
            #if os(iOS)
            .environment(\.editMode, .constant(.active))
            #endif
            .navigationTitle("ピン留めの編集")
            .inlineTitle()
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("完了") { dismiss() } }
            }
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: 440)
        #endif
    }

    private func row(_ pin: Pin) -> some View {
        HStack {
            Text(title(pin) ?? "")
                .accessibilityActions {
                    if shown.first != pin {
                        Button("上へ移動") { move(pin, by: -1) }
                    }
                    if shown.last != pin {
                        Button("下へ移動") { move(pin, by: 1) }
                    }
                }
            Spacer()
            Button("ピン留めを外す", systemImage: "pin.slash") { pins.remove([pin]) }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
        }
    }

    private func move(_ pin: Pin, by step: Int) {
        guard let index = shown.firstIndex(of: pin), shown.indices.contains(index + step) else { return }
        var order = shown
        order.swapAt(index, index + step)
        pins.reorder(order)
    }
}
