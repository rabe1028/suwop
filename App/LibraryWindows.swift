import Foundation
import SuwopShell

extension LibraryModel {
    func resetWindows() {
        refreshReads?.cancel()
        gallery?.close()
        gallery = nil
        galleryRequest = nil
        registry = WindowRegistry()
        query = nil
        catalogSeq = -1
        selection = SelectionCounts(assets: 0, photos: 0)
        libraryInfo = nil
        albums = []
        detail = nil
        histories = [:]
        receipts = []
        transferTargets = []
        trashRows = []
        trashCounts = nil
    }

    func updateWindows(_ snapshot: RuntimeSnapshot) {
        guard let reader = snapshot.query else { return }
        if query !== reader {
            resetWindows()
            query = reader
        }
        let changed = catalogSeq != snapshot.catalogSeq
        catalogSeq = snapshot.catalogSeq
        registry.changed(snapshot.catalogSeq)
        if changed {
            shell?.catalogChanged?()
        }
        openGallery(grouping)
        refreshReads?.cancel()
        refreshReads = Task {
            do {
                let counts = try await reader.selectionSummary()
                try Task.checkCancellation()
                selection = counts
                let summary = try await reader.librarySummary()
                try Task.checkCancellation()
                libraryInfo = summary
                let targets = try await reader.transferTargets()
                try Task.checkCancellation()
                transferTargets = targets
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.userFacingMessage
                }
            }
        }
    }

    func makeWindow(_ request: GalleryLayout, reader: LibraryQuery) -> PhotoWindow {
        let window = PhotoWindow(query: reader, request: request) { [weak self] refs, start in
            self?.precache(refs, start: start)
        }
        registry.register(window)
        return window
    }

    func openGallery(_ grouping: Grouping) {
        self.grouping = grouping
        guard let query, let spec = view?.browser else { return }
        let request = GalleryLayout(grouping: grouping, spec: spec)
        let previous = galleryRequest.flatMap { try? Wire.encoder().encode($0) }
        if let previous, previous == (try? Wire.encoder().encode(request)) {
            return
        }
        gallery?.close()
        galleryRequest = request
        let window = makeWindow(request, reader: query)
        gallery = window
        Task { await window.reload() }
    }

    func readAlbums(after: AlbumCursor? = nil) async {
        guard let query else { return }
        do {
            let rows = try await query.albums(.init(after: after, limit: 100))
            try Task.checkCancellation()
            if self.query === query {
                albums = rows
            }
        } catch {
            if !Task.isCancelled {
                errorMessage = error.userFacingMessage
            }
        }
    }

    func readHistory(_ family: HistoryFamily, after: Int64? = nil) async {
        guard let query else { return }
        do {
            let page = try await query.journalPage(.init(after: after, family: family, limit: 25))
            try Task.checkCancellation()
            if self.query === query {
                histories[family] = page
            }
        } catch {
            if !Task.isCancelled {
                errorMessage = error.userFacingMessage
            }
        }
    }

    func readTrash(after: Int64? = nil) async {
        guard let query else { return }
        do {
            let summary = try await query.trashSummary()
            var rows: [TrashRow] = []
            if let scope = summary.verified ?? summary.scopes.first?.key {
                rows = try await query.trashPage(.init(after: after, limit: 100, scope: scope))
            }
            try Task.checkCancellation()
            guard self.query === query else { return }
            trashCounts = summary
            trashRows = rows
        } catch {
            if !Task.isCancelled {
                errorMessage = error.userFacingMessage
            }
        }
    }
}
