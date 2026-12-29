import SuwopShell

extension LibraryModel {
    func refreshAlbums(preservingError: Bool = true) {
        albumsRequested = true
        if isBusy {
            deferredRefreshes.albums = true
        } else {
            send(["type": .string("refreshAlbums")], preservingError: preservingError)
        }
    }

    func editCollection(provider: Provider, edit: CollectionEdit) {
        do { try send(["type": .string("editCollection"), "provider": .string(provider.rawValue), "edit": .from(edit)])
        } catch { errorMessage = error.userFacingMessage }
    }

    func createAlbum(provider: Provider, title: String) {
        send(["type": .string("createAlbum"), "provider": .string(provider.rawValue), "title": .string(title)])
    }

    func editAlbum(_ key: AlbumKey, action: AlbumAction, title: String? = nil, keys: [AssetKey] = []) {
        do {
            try send([
                "type": .string("editAlbum"),
                "key": .from(key),
                "edit": .from(AlbumEdit(action: action, keys: keys, title: title)),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }
}
