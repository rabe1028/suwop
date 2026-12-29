import SuwopShell
import SwiftUI

struct PhotoInfo: View {
    private let referenceKeys: Set<AssetKey>
    private let isLeaving: Bool
    @ObservedObject var model: LibraryModel
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.dismiss) private var dismiss
    private let showHistory: () -> Void
    @State private var pendingTransfer: TransferChoice?
    @State private var pendingMetadata: MetadataTarget?

    init(
        photo: UnifiedPhoto, model: LibraryModel, isLeaving: Bool = false, showHistory: @escaping () -> Void = {}
    ) {
        self.showHistory = showHistory
        self.isLeaving = isLeaving
        referenceKeys = Set(photo.assets.map(\.key))
        self.model = model
    }

    private var photo: UnifiedPhoto? {
        isLeaving ? nil : model.details.first { $0.shares(referenceKeys) }?.photo
    }

    var body: some View {
        NavigationStack {
            Group {
                if let photo {
                    details(photo)
                } else if !isLeaving {
                    ContentUnavailableView(
                        "写真を表示できません",
                        systemImage: "photo",
                        description: Text("アクセスが変わりました。一覧を更新してください。")
                    )
                }
            }
            .onChange(of: model.thumbnailGeneration) {
                pendingMetadata = nil
                pendingTransfer = nil
            }
            .navigationTitle("情報").inlineTitle()
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
            .sheet(item: $pendingMetadata) {
                PhotoMetadataEditor(target: $0, model: model)
                    .preferredColorScheme(colorScheme)
                    .showsLibraryErrors(of: model)
            }
            .confirmationDialog(
                pendingTransfer?.intent == .move ? "移動の準備を開始しますか？" : "原本をコピーしますか？",
                isPresented: Binding(
                    get: { pendingTransfer != nil },
                    set: {
                        if !$0 {
                            pendingTransfer = nil
                        }
                    }
                ),
                titleVisibility: .visible
            ) {
                if let pendingTransfer {
                    Button(pendingTransfer.intent == .move ? "コピーして移動を準備" : "コピーを開始") {
                        model.transfer(
                            keys: pendingTransfer.keys,
                            to: pendingTransfer.target,
                            intent: pendingTransfer.intent
                        )
                        showHistory()
                    }
                }
            } message: {
                Text("""
                \(pendingTransfer?.title ?? "")します。\
                原本のダウンロード・アップロード・検証に通信量と一時空き容量が必要です。この段階では元データを削除しません。
                """)
            }
        }
        .libraryErrorAlert(model)
        #if os(macOS)
            .frame(minWidth: 580, minHeight: 640)
        #else
            .presentationDetents([.medium, .large])
            .presentationBackground(.thickMaterial)
        #endif
    }

    private func details(_ photo: UnifiedPhoto) -> some View {
        List {
            PhotoFacts(photo: photo, model: model) { pendingMetadata = $0 }
            Section("保存先") {
                ForEach(model.connectedProviders(holding: photo), id: \.self) { provider in
                    PhotoCopies(photo: photo, provider: provider)
                }
            }
            PhotoTransfers(photo: photo, model: model) { pendingTransfer = $0 }
            PhotoDeletion(photo: photo, model: model)
        }
    }
}

private extension UnifiedPhoto {
    func copies(on provider: Provider) -> [StoredAsset] {
        assets.filter { $0.key.provider == provider }
    }
}

private extension LibraryModel {
    func connectedProviders(holding photo: UnifiedPhoto) -> [Provider] {
        Provider.allCases.filter { provider in
            photo.assets.contains { $0.key.provider == provider } || isConnected(provider)
        }
    }

    private func isConnected(_ provider: Provider) -> Bool {
        switch provider {
        case .apple: libraryInfo?.appleAccess != .unavailable
        case .immich: view?.immichConnections.isEmpty == false
        case .amazon: view?.amazonConnections.isEmpty == false
        }
    }
}

private struct PhotoFacts: View {
    let photo: UnifiedPhoto
    @ObservedObject var model: LibraryModel
    let edit: (MetadataTarget) -> Void

    private var shown: StoredAsset? {
        let key = model.displayedSource(photo)?.key
        return photo.assets.first { $0.key == key } ?? photo.assets.first
    }

    var body: some View {
        Section {
            if let shown {
                VStack(alignment: .leading, spacing: 4) {
                    Text(shown.capturedAt?.formatted(date: .complete, time: .shortened) ?? "撮影日時不明")
                        .font(.headline)
                    Text(shown.name).font(.subheadline).foregroundStyle(.secondary)
                }.accessibilityElement(children: .combine)
                if let map = map(of: shown) {
                    Link(destination: map) { Label("撮影場所をマップで開く", systemImage: "map") }
                }
            }
            ForEach(model.metadataTargets(photo)) { target in
                Button { edit(target) } label: {
                    Label(title(target), systemImage: "calendar.badge.clock")
                }
                .disabled(model.isBusy || !model.canOperate(
                    on: photo.assets.filter { $0.key.provider == target.provider }, of: photo
                ))
            }
        } footer: {
            Text(facts.joined(separator: "・"))
        }
    }

    private func map(of asset: StoredAsset) -> URL? {
        guard let latitude = asset.latitude, let longitude = asset.longitude else { return nil }
        return URL(string: "https://maps.apple.com/?ll=\(latitude),\(longitude)")
    }

    private func title(_ target: MetadataTarget) -> String {
        model.metadataTargets(photo).count > 1 ? "\(target.provider.title) の日時・位置情報を変更" : "日時・位置情報を変更"
    }

    private var facts: [String] {
        [photo.presence.title, photo.rawFormatTitle, photo.hasImmichStack ? "Immich スタック（閲覧可能な原本のみ）" : nil]
            .compactMap(\.self)
    }
}

private struct PhotoCopies: View {
    let photo: UnifiedPhoto
    let provider: Provider

    var body: some View {
        let assets = photo.copies(on: provider)
        if assets.isEmpty {
            LabeledContent(provider.title) { Text("見つかっていません") }
        } else {
            DisclosureGroup {
                ForEach(assets) { asset in
                    LabeledContent("撮影日時") {
                        Text(asset.capturedAt?.formatted(date: .abbreviated, time: .shortened) ?? "不明")
                    }.font(.subheadline)
                    ForEach(asset.resources) { resource in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(resource.name).font(.subheadline)
                            Text(resource.sha1.map { "SHA-1: \($0)" } ?? "原本未照合")
                                .font(.caption2.monospaced()).foregroundStyle(.secondary)
                                .textSelection(.enabled)
                        }
                    }
                    if let latitude = asset.latitude, let longitude = asset.longitude {
                        Text("位置: \(latitude), \(longitude)").font(.caption).textSelection(.enabled)
                    }
                }
            } label: {
                LabeledContent(provider.title) { Text(summary(of: assets)) }
            }
            ForEach(Array(Set(assets.flatMap(\.deletionBlockers))).sorted(), id: \.self) {
                Text($0).font(.caption).foregroundStyle(.orange)
            }
        }
    }

    private func summary(of assets: [StoredAsset]) -> String {
        let resources = assets.flatMap(\.resources)
        let formats = resources.map(\.formatTitle).reduce(into: [String]()) { found, title in
            if !found.contains(title) {
                found.append(title)
            }
        }
        let bytes = resources.compactMap(\.bytes).reduce(0, +)
        let size = bytes > 0 ? ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) : nil
        let copies = assets.count > 1 ? "\(assets.count) 件" : nil
        return ([copies, formats.joined(separator: "＋"), size].compactMap(\.self)).joined(separator: "・")
    }
}

private struct PhotoTransfers: View {
    let photo: UnifiedPhoto
    @ObservedObject var model: LibraryModel
    let start: (TransferChoice) -> Void

    var body: some View {
        let choices = model.transferChoices(for: photo)
        if !choices.isEmpty {
            Section {
                ForEach(choices) { choice in
                    Button { start(choice) } label: { Label(choice.title, systemImage: choice.symbol) }
                        .disabled(!choice.enabled)
                }
            } header: { Text("コピーと移動") } footer: {
                Text("すべての原本を検証しながらコピーします。移動では、確認画面で両方を再検証してから元を削除します。編集履歴・アルバム・人物は移しません。")
            }
        }
    }
}

private struct PhotoDeletion: View {
    let photo: UnifiedPhoto
    @ObservedObject var model: LibraryModel

    var body: some View {
        let apple = photo.copies(on: .apple)
        let immich = photo.copies(on: .immich)
        if !apple.isEmpty || !immich.isEmpty {
            Section {
                if !apple.isEmpty {
                    Button(
                        apple.count > 1 ? "Apple 側のすべての \(apple.count) 件を削除" : "Apple Photos から削除",
                        role: .destructive
                    ) { model.trashOnApple([photo]) }
                        .disabled(model.isBusy || !model.canOperate(on: apple, of: photo))
                }
                if !immich.isEmpty {
                    Button("Immich のゴミ箱に移す", role: .destructive) { model.trashOnImmich([photo]) }
                        .disabled(model.isBusy || !model.canOperate(on: immich, of: photo))
                }
                if photo.presence == .both {
                    Button("両方から削除（原本一致のみ）", role: .destructive) { model.trashBoth(photo) }
                        .disabled(model.isBusy || !model.canOperate(on: photo.assets, of: photo))
                        .accessibilityIdentifier("trashBoth")
                }
            } footer: {
                if photo.presence == .both {
                    Text("両方から削除すると、先に Immich のゴミ箱へ移し、次に Apple Photos 側の削除を確認します。途中で止めると Immich 側だけがゴミ箱に残ります。")
                }
            }
        }
    }
}
