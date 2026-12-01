import SuwopShell
import Testing

private func viewerPhoto(_ keys: [AssetKey]) -> UnifiedPhoto {
    UnifiedPhoto(assets: keys.map {
        StoredAsset(
            appleVisibility: .visible,
            key: $0,
            name: "same-name.jpg",
            revision: "1",
            resources: [],
            isFavorite: false
        )
    }, presence: .both)
}

private func viewerKey(_ id: String, provider: Provider = .apple, scope: String = "fixture") -> AssetKey {
    AssetKey(provider: provider, scope: scope, assetID: id)
}

private func viewerIndex(
    _ photos: [UnifiedPhoto], visible: [String] = [], albums: [AlbumView] = []
) throws -> LibraryPresentationIndex {
    var view = try CoreBridge().call(2).decode(ViewModel.self)
    view.photos = photos
    view.browser.photoIDs = visible
    view.albums = albums
    return LibraryPresentationIndex(view: view)
}

@Test func viewerKeepsTheSurvivingCopyWhenEitherMemberDisappears() throws {
    let apple = viewerKey("apple")
    let remote = viewerKey("remote", provider: .immich)
    let combined = viewerPhoto([apple, remote])
    for removed in [apple, remote] {
        var cursor = PhotoViewerCursor(anchor: apple)
        cursor.remember(combined)
        cursor.point(to: remote, in: combined)
        let survivor = viewerPhoto(combined.assets.map(\.key).filter { $0 != removed })
        let index = try viewerIndex([survivor])
        let located = cursor.photo(in: index)
        #expect(located?.id == survivor.id)
        if let located {
            cursor.remember(located)
        }
        #expect(cursor.anchor == survivor.assets.first?.key)
        #expect(cursor.photo(in: index)?.id == survivor.id)
    }
}

@Test func viewerFollowsTheSelectedMemberThroughCatalogSplitsAndMerges() throws {
    let first = viewerKey("first")
    let second = viewerKey("second")
    let new = viewerKey("new")
    let combined = viewerPhoto([first, second])
    var cursor = PhotoViewerCursor(anchor: first)
    cursor.point(to: second, in: combined)
    let split = [viewerPhoto([first]), viewerPhoto([second])]
    #expect(try cursor.photo(in: viewerIndex(split))?.id == split[1].id)
    let merged = viewerPhoto([new, second])
    #expect(try cursor.photo(in: viewerIndex([viewerPhoto([first]), merged]))?.id == merged.id)
    cursor.remember(merged)
    #expect(cursor.anchor == second)
}

@Test func viewerNavigationDoesNotReviveThePreviousPhotoOrAnotherAccount() throws {
    let first = viewerKey("first")
    let second = viewerKey("second")
    let combined = viewerPhoto([first, second])
    let next = viewerPhoto([viewerKey("next")])
    var cursor = PhotoViewerCursor(anchor: first)
    cursor.remember(combined)
    cursor.point(to: next.assets[0].key, in: next)
    #expect(try cursor.photo(in: viewerIndex([combined])) == nil)
    #expect(try cursor.photo(in: viewerIndex([viewerPhoto([viewerKey("next", scope: "another-account")])])) == nil)
    #expect(try cursor.photo(in: viewerIndex([])) == nil)
}

@Test func viewerUsesTheFirstCatalogMatchForAnAnchorOrSurvivingMember() throws {
    let anchor = viewerKey("anchor")
    let first = viewerKey("first")
    let second = viewerKey("second")
    let firstPhoto = viewerPhoto([first])
    let secondPhoto = viewerPhoto([second])
    let anchoredPhoto = viewerPhoto([anchor, first])
    var cursor = PhotoViewerCursor(anchor: anchor)
    cursor.remember(viewerPhoto([anchor, first, second]))

    let anchored = try viewerIndex([secondPhoto, anchoredPhoto, viewerPhoto([anchor])])
    #expect(cursor.photo(in: anchored)?.id == anchoredPhoto.id)
    let split = try viewerIndex([secondPhoto, firstPhoto], visible: [firstPhoto.id, secondPhoto.id])
    #expect(cursor.photo(in: split)?.id == secondPhoto.id)
    let reversed = try viewerIndex([firstPhoto, secondPhoto], visible: [secondPhoto.id, firstPhoto.id])
    #expect(cursor.photo(in: reversed)?.id == firstPhoto.id)
}

@Test func viewerPagesKeepAlbumAndGalleryOrderAndAppendOnlyAnUnlistedPhoto() throws {
    let first = viewerPhoto([viewerKey("first")])
    let second = viewerPhoto([viewerKey("second")])
    let third = viewerPhoto([viewerKey("third")])
    let album = AlbumKey(provider: .apple, scope: "fixture", albumID: "album")
    let stored = StoredAlbum(
        key: album,
        permissions: AlbumPermissions(add: false, delete: false, remove: false, rename: false),
        title: "Album"
    )
    let index = try viewerIndex(
        [first, second, third],
        visible: [first.id, second.id],
        albums: [AlbumView(access: .full, album: stored, photoIDs: [second.id, "missing", first.id, second.id])]
    )

    let albumPages = index.viewerPages(showing: second, in: album, organizationReview: false)
    #expect(albumPages.map(\.id) == [second.id, first.id, second.id])
    #expect(albumPages.position == 0)
    #expect(albumPages[albumPages.position + 1].id == first.id)

    let unlisted = index.viewerPages(showing: third, in: album, organizationReview: false)
    #expect(unlisted.map(\.id) == [second.id, first.id, second.id, third.id])
    #expect(unlisted.position == 3)
    #expect(unlisted[unlisted.position - 1].id == second.id)
    #expect(unlisted[unlisted.position].id == third.id)

    let gallery = index.viewerPages(showing: second, in: nil, organizationReview: false)
    #expect(gallery.map(\.id) == [first.id, second.id])
    #expect(gallery.position == 1)
    let noPhoto = index.viewerPages(showing: nil, in: nil, organizationReview: false)
    #expect(noPhoto.map(\.id) == gallery.map(\.id))
    #expect(noPhoto.position == 0)

    let missingAlbum = AlbumKey(provider: .apple, scope: "other", albumID: album.albumID)
    let missing = index.viewerPages(showing: third, in: missingAlbum, organizationReview: false)
    #expect(missing.map(\.id) == [third.id])
    #expect(missing.position == 0)
    let review = index.viewerPages(showing: third, in: album, organizationReview: true)
    #expect(review.map(\.id) == [third.id])
    #expect(review.position == 0)
}
