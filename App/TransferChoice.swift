import SuwopShell

struct TransferChoice: Identifiable {
    let source: GalleryDestinationKey
    let connection: GalleryDestinationKey
    let title: String
    let keys: [AssetKey]
    let target: TransferTarget
    let intent: TransferIntent
    let enabled: Bool

    var id: [String] {
        [source, connection].flatMap { [$0.provider.rawValue, $0.scope] } + [intent.rawValue]
    }

    var symbol: String {
        intent == .move ? "arrow.right.square" : "plus.square.on.square"
    }
}

extension LibraryModel {
    /// A move deletes the original, so a photo in several places always says which one it leaves.
    func transferChoices(for photo: UnifiedPhoto) -> [TransferChoice] {
        let groups = Dictionary(grouping: photo.assets) {
            GalleryDestinationKey(provider: $0.key.provider, scope: $0.key.scope)
        }.sorted { ($0.key.provider.rawValue, $0.key.scope) < ($1.key.provider.rawValue, $1.key.scope) }
        return groups.flatMap { source, assets in
            let origin = groups.count > 1 ? "\(contextualConnectionTitle(source)) から " : ""
            let movable = info(photo)?.moveSources.contains(source) == true
            let enabled = canTransfer && canOperate(
                on: photo.assets.filter { $0.key.provider == source.provider }, of: photo
            )
            return transferTargets.flatMap { target -> [TransferChoice] in
                guard let connection = target.connection, connection != source else { return [] }
                let destination = origin + contextualConnectionTitle(connection)
                let intents: [TransferIntent] = movable && target.acceptsMove ? [.copy, .move] : [.copy]
                return intents.map { intent in
                    TransferChoice(
                        source: source,
                        connection: connection,
                        title: destination + (intent == .move ? " へ移動" : " にコピー"),
                        keys: assets.map(\.key),
                        target: target,
                        intent: intent,
                        enabled: enabled
                    )
                }
            }
        }
    }

    func canOperate(on assets: [StoredAsset], of photo: UnifiedPhoto) -> Bool {
        let keys = Set(operationKeys(photo))
        return assets.allSatisfy { keys.contains($0.key) }
    }
}
