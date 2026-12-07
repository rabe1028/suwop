import Foundation
import SuwopShell

struct GalleryStorageChoice: Identifiable {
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
        // Mirrors Rust `immich_live_writes::CURRENT_SCHEMA_VERSION`; Rust still gates every write.
        view?.state.schemaVersion == 12
    }

    var amazonConnections: [AmazonConnection] {
        (view?.state.amazonConnections ?? []).sorted { $0.scope < $1.scope }
    }

    var configuredImmich: [ImmichConnection] {
        (view?.state.immichConnections ?? []).sorted { $0.scope < $1.scope }
    }

    var storageConnections: [GalleryStorageChoice] {
        var destinations = view?.galleryDestinations ?? []
        let known = Set(destinations.map(\.key))
        let names = view?.state.connectionNames ?? []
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
        if let view, !view.state.appleScope.isEmpty {
            configured.append(GalleryDestination(
                host: nil, key: .init(provider: .apple, scope: view.state.appleScope), label: nil
            ))
        }
        destinations.append(contentsOf: configured.filter { !known.contains($0.key) })
        return GalleryStorageChoice.named(destinations)
    }

    var galleryStorageChoices: [GalleryStorageChoice] {
        let keys = Set((view?.galleryDestinations ?? []).map(\.key))
        return storageConnections.filter { keys.contains($0.id) }
    }

    var copyDestinations: [GalleryStorageChoice] {
        storageConnections.filter { destination in
            switch destination.id.provider {
            case .apple: true
            case .immich: configuredImmich.contains { $0.scope == destination.id.scope }
            case .amazon: amazonConnections.contains { $0.scope == destination.id.scope }
            }
        }
    }

    func hasConnection(_ provider: Provider) -> Bool {
        switch provider {
        case .apple: true
        case .immich: !configuredImmich.isEmpty
        case .amazon: !amazonConnections.isEmpty
        }
    }

    func connectionTitle(_ key: GalleryDestinationKey) -> String {
        storageConnections.first { $0.id == key }?.title ?? key.provider.title
    }

    func contextualConnectionTitle(_ key: GalleryDestinationKey) -> String {
        let hasName = view?.state.connectionNames.contains { $0.key == key } == true
        let siblings = storageConnections.filter { $0.id.provider == key.provider }.count
        return hasName || siblings > 1 ? connectionTitle(key) : key.provider.title
    }

    func previewConnectionTitle(_ key: AssetKey) -> String {
        contextualConnectionTitle(GalleryDestinationKey(provider: key.provider, scope: key.scope))
    }

    func isActiveConnection(_ key: GalleryDestinationKey) -> Bool {
        switch key.provider {
        case .apple:
            key.scope == view?.state.appleScope
        case .immich:
            view?.state.connection.map { settings in
                configuredImmich.contains {
                    $0.scope == key.scope && $0.settings.credentialID == settings.credentialID
                }
            } ?? false
        case .amazon:
            key.scope == view?.state.amazonConnection?.scope
        }
    }

    func updateConnectionName(_ key: GalleryDestinationKey, name: String) {
        do {
            try send([
                "type": .string("setConnectionName"),
                "destination": .from(key),
                "name": .string(name),
            ])
        } catch { errorMessage = error.localizedDescription }
    }

    func copy(keys: [AssetKey], to destination: GalleryDestinationKey, move: Bool = false) {
        do {
            try send([
                "type": .string("copyToConnection"),
                "keys": .from(keys),
                "intent": .string(move ? "move" : "copy"),
                "id": .string(UUID().uuidString),
                "now": .number(Date().timeIntervalSince1970),
                "destination": .from(destination),
            ])
            showTransfers = true
        } catch { errorMessage = error.localizedDescription }
    }

    func copy(_ photo: UnifiedPhoto, from provider: Provider, to destination: Provider? = nil, move: Bool = false) {
        do {
            let keys = photo.assets.filter { $0.key.provider == provider }.map(\.key)
            var event: [String: JSONValue] = try [
                "type": .string(destination == nil ? "copy" : "copyTo"),
                "keys": .from(keys),
                "intent": .string(move ? "move" : "copy"),
                "id": .string(UUID().uuidString),
                "now": .number(Date().timeIntervalSince1970),
            ]
            if let destination {
                event["destination"] = try .from(destination)
            }
            send(event)
            showTransfers = true
        } catch { errorMessage = error.localizedDescription }
    }
}
