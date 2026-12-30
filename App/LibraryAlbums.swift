import SuwopShell

extension LibraryModel {
    /// Once read, the albums follow the photo library by themselves.
    /// A search finds photos without them, so it says nothing and tries again the next time.
    func loadAlbums() {
        if !albumsRequested || deferredRefreshes.missedAlbums {
            refreshAlbums(quietly: true)
        }
    }

    func refreshAlbums(preservingError: Bool = true, quietly: Bool = false) {
        albumsRequested = true
        deferredRefreshes.missedAlbums = false
        deferredRefreshes.quietAlbums = quietly
        guard !isBusy else {
            deferredRefreshes.albums = true
            return
        }
        send(["type": .string("refreshAlbums")], preservingError: preservingError, quietly: quietly) { [weak self] in
            self?.deferredRefreshes.missedAlbums = !$0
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
