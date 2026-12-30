import Foundation
import SuwopShell

struct GalleryStorageChoice: Identifiable, Equatable {
    let id: GalleryDestinationKey
    let title: String

    static func named(_ destinations: [GalleryDestination]) -> [Self] {
        let titles = destinations.map(\.baseTitle)
        let counts = Dictionary(grouping: titles, by: \.self).mapValues(\.count)
        var positions: [String: Int] = [:]
        return zip(destinations, titles).map { destination, title in
            if counts[title, default: 0] > 1 {
                positions[title, default: 0] += 1
                return Self(id: destination.key, title: "\(title)（接続 \(positions[title, default: 0])）")
            }
            return Self(id: destination.key, title: title)
        }
    }
}

extension GalleryDestination {
    var baseTitle: String {
        if let label {
            return "\(key.provider.title)（\(label)）"
        }
        guard key.provider == .immich, let host else { return key.provider.title }
        return "\(key.provider.title)（\(host)）"
    }
}

extension LibraryModel {
    func configureAmazon(_ account: String, replacing scope: String? = nil) {
        var event: [String: JSONValue] = [
            "type": .string(scope == nil ? "addAmazonConnection" : "reconnectAmazonConnection"),
            "credential_id": .string(account),
            "now": .number(Date().timeIntervalSince1970),
        ]
        if let scope {
            event["scope"] = .string(scope)
        }
        pendingConnectionEvents.append(event)
        if !isBusy {
            resumeAmazonConnection()
        }
    }

    func resumeAmazonConnection() {
        guard canStartWork, !pendingConnectionEvents.isEmpty else { return }
        send(pendingConnectionEvents.removeFirst())
    }

    var libraryReady: Bool {
        view?.libraryReadiness == .ready
    }

    var amazonConnections: [AmazonConnection] {
        (view?.amazonConnections ?? []).sorted { $0.scope < $1.scope }
    }

    var configuredImmich: [ImmichConnection] {
        (view?.immichConnections ?? []).sorted { $0.scope < $1.scope }
    }

    var storageConnections: [GalleryStorageChoice] {
        var destinations = libraryInfo?.destinations ?? []
        let known = Set(destinations.map(\.key))
        let names = view?.connectionNames ?? []
        func label(_ key: GalleryDestinationKey) -> String? {
            names.first { $0.key == key }?.name
        }
        let immich = configuredImmich.map { connection in
            let key = GalleryDestinationKey(provider: .immich, scope: connection.scope)
            return GalleryDestination(
                host: URLComponents(string: connection.settings.address)?.host, key: key, label: label(key)
            )
        }
        let amazon = amazonConnections.map { connection in
            let key = GalleryDestinationKey(provider: .amazon, scope: connection.scope)
            return GalleryDestination(host: nil, key: key, label: label(key))
        }
        var configured = immich + amazon
        if let view, !view.appleScope.isEmpty {
            configured.append(GalleryDestination(
                host: nil, key: .init(provider: .apple, scope: view.appleScope), label: nil
            ))
        }
        destinations.append(contentsOf: configured.filter { !known.contains($0.key) })
        return GalleryStorageChoice.named(destinations)
    }

    var galleryStorageChoices: [GalleryStorageChoice] {
        var keys = Set((libraryInfo?.destinations ?? []).map(\.key))
        if let chosen = libraryBrowse.destination {
            keys.insert(chosen)
        }
        return storageConnections.filter { keys.contains($0.id) }
    }

    /// Storage that is only out of reach for now keeps its filter.
    func forgetDisconnectedStorage() {
        guard let chosen = libraryBrowse.destination, view != nil,
              !storageConnections.contains(where: { $0.id == chosen }) else { return }
        var next = libraryBrowse
        next.destination = nil
        show(next)
    }

    func connectionTitle(_ key: GalleryDestinationKey) -> String {
        storageConnections.first { $0.id == key }?.title ?? key.provider.title
    }

    func contextualConnectionTitle(_ key: GalleryDestinationKey) -> String {
        let hasName = view?.connectionNames.contains { $0.key == key } == true
        let siblings = storageConnections.filter { $0.id.provider == key.provider }.count
        return hasName || siblings > 1 ? connectionTitle(key) : key.provider.title
    }

    func previewConnectionTitle(_ key: AssetKey) -> String {
        contextualConnectionTitle(GalleryDestinationKey(provider: key.provider, scope: key.scope))
    }

    func isActiveConnection(_ key: GalleryDestinationKey) -> Bool {
        switch key.provider {
        case .apple:
            key.scope == view?.appleScope
        case .immich:
            view?.connection.map { settings in
                configuredImmich.contains {
                    $0.scope == key.scope && $0.settings.credentialID == settings.credentialID
                }
            } ?? false
        case .amazon:
            key.scope == view?.amazonConnection?.scope
        }
    }

    func updateConnectionName(_ key: GalleryDestinationKey, name: String) {
        do {
            try send([
                "type": .string("setConnectionName"),
                "destination": .from(key),
                "name": .string(name),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    func transfer(keys: [AssetKey], to target: TransferTarget, intent: TransferIntent) {
        do {
            let connection = target.scopedTransfer ? target.connection : nil
            let destination: JSONValue = if let connection {
                try .from(connection)
            } else {
                try .from(target.provider)
            }
            try send([
                "type": .string(connection == nil ? "copyTo" : "copyToConnection"),
                "keys": .from(keys),
                "intent": .from(intent),
                "id": .string(UUID().uuidString),
                "now": .number(Date().timeIntervalSince1970),
                "destination": destination,
            ])
        } catch { errorMessage = error.userFacingMessage }
    }
}
