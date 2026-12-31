import SuwopShell
import SwiftUI

struct PhotoStorage: View {
    let photo: UnifiedPhoto
    @ObservedObject var model: LibraryModel

    var body: some View {
        Section("保存先") {
            ForEach(model.connectedProviders(holding: photo), id: \.self) { provider in
                PhotoCopies(photo: photo, provider: provider)
            }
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
        let copies = assets.count > 1 ? "\(assets.count) 件" : nil
        return [copies, assets.flatMap(\.resources).formatSummary].compactMap(\.self).joined(separator: "・")
    }
}

struct PhotoTransfers: View {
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

struct PhotoDeletion: View {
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
