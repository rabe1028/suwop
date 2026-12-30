import Foundation
import SuwopShell

@MainActor struct LibraryHistory {
    struct Page {
        let after: Int64?
        let window: JournalWindow
    }

    var pages: [HistoryFamily: Page] = [:]
    let trash = RowPages<TrashRow>()
    var trashCounts: TrashCounts?

    subscript(family: HistoryFamily) -> [JournalEntry]? {
        pages[family]?.window.rows
    }
}

extension LibraryModel {
    var trashRows: [TrashRow] {
        history.trash.rows
    }

    var trashCounts: TrashCounts? {
        history.trashCounts
    }

    func resetWindows() {
        refreshReads?.cancel()
        opening?.cancel()
        gallery?.close()
        gallery = nil
        galleryRequest = nil
        registry = WindowRegistry()
        query = nil
        catalogSeq = -1
        selection = SelectionCounts(assets: 0, photos: 0)
        libraryInfo = nil
        details.withdraw()
        transferTargets = []
        history = LibraryHistory()
        historyRequests = [:]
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
        // A newly published failure belongs to the new access state. Only
        // redact a diagnostic retained from before this publication.
        let previousDiagnostic = errorMessage
        let checkingFull = deferredRefreshes.verifyingFullNotice || deferredRefreshes.fullNotice
        let finalCheck = deferredRefreshes.verifyingFullNotice && !snapshot.view.busy
        refreshReads = Task {
            do {
                if let gallery, changed {
                    await gallery.refresh(sinceLayoutBelow: snapshot.catalogSeq)
                }
                // Batch the small publications into one MainActor turn. Always
                // reconcile access even if one of the auxiliary reads fails.
                try Task.checkCancellation()
                async let counts = reader.selectionSummary()
                async let targets = reader.transferTargets()
                let summary = try await reader.librarySummary()
                #if os(macOS)
                    LocalTelemetry.shared?.gauge(.pending, summary.pendingAppleCount)
                #endif
                try Task.checkCancellation()
                let lostAccess = libraryInfo.map {
                    $0.appleAccess != .unavailable && $0.appleAccess != summary.appleAccess
                } ?? false
                // The gate temporarily closes while a build without history
                // rescans. Always redact on a confirmed downgrade.
                let redact = checkingFull
                    ? (summary.appleAccess == .limited || (finalCheck && summary.appleAccess != .full))
                    : (lostAccess && !preservingDiagnostic)
                let retained = previousDiagnostic != snapshot.view.error && errorMessage == previousDiagnostic
                if redact, retained, previousDiagnostic != nil {
                    redactErrorAfterAccessChange()
                }
                let values: (SelectionCounts, [TransferTarget])
                do {
                    values = try await (counts, targets)
                } catch {
                    try Task.checkCancellation()
                    libraryInfo = summary
                    throw error
                }
                try Task.checkCancellation()
                libraryInfo = summary
                selection = values.0
                transferTargets = values.1
                forgetDisconnectedStorage()
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.userFacingMessage
                }
            }
        }
    }

    func makeWindow(_ request: GalleryLayout, reader: LibraryQuery) -> PhotoWindow {
        let window = PhotoWindow(
            query: reader,
            request: request,
            preloadFirstRow: false,
            precache: { [weak self] refs, start in
                self?.precache(refs, start: start)
            },
            measured: { milliseconds in
                let seconds = milliseconds / 1000
                let start = ProcessInfo.processInfo.systemUptime - seconds
                PerformanceTrace.measured(.galleryPage, start: start, duration: seconds)
            }
        )
        registry.register(window)
        return window
    }

    func show(_ next: LibraryBrowse) {
        let previous = libraryBrowse
        guard next != previous else { return }
        libraryBrowse = next
        browseSettings.map(next.remember)
        if previous.grouping != next.grouping {
            openGallery(next.grouping)
        }
        browse(next.options)
        if next.unordered != previous.unordered, selection.photos > 0 || gallerySelectionPending {
            keepSelection(shownBy: next.options)
        }
    }

    /// The photos on screen stay until the ones that replace them can be drawn.
    func openGallery(_ grouping: Grouping) {
        self.grouping = grouping
        guard let query, let spec = view?.browser else { return }
        let request = GalleryLayout(grouping: grouping, spec: spec)
        let previous = galleryRequest.flatMap { try? Wire.encoder().encode($0) }
        if let previous, previous == (try? Wire.encoder().encode(request)) {
            return
        }
        galleryRequest = request
        let window = makeWindow(request, reader: query)
        opening?.cancel()
        guard let shown = gallery, shown.layout != nil else {
            gallery?.close()
            gallery = window
            opening = Task { await window.reload() }
            return
        }
        window.resize(shown.width)
        opening = Task {
            await window.open()
            guard !Task.isCancelled else { return window.close() }
            gallery = window
            shown.close()
        }
    }

    func readHistory(_ family: HistoryFamily, after: Int64? = nil) async {
        guard let query else { return }
        let token = UUID()
        historyRequests[family] = token
        do {
            let page = try await query.journalWindow(.init(after: after, family: family, limit: 25))
            try Task.checkCancellation()
            if self.query === query, historyRequests[family] == token {
                history.pages[family] = .init(after: after, window: page)
            }
        } catch {
            if !Task.isCancelled {
                errorMessage = error.userFacingMessage
            }
        }
    }

    func readTrash() async {
        await reading { query in
            let summary = try await query.trashSummary()
            try Task.checkCancellation()
            if self.query === query {
                history.trashCounts = summary
            }
        }
        await reload(history.trash, trashPage)
    }

    func trashPage(_ query: LibraryQuery, after last: TrashRow?, limit: Int64) async throws -> [TrashRow] {
        guard let scope = trashCounts?.verified ?? trashCounts?.scopes.first?.key else { return [] }
        return try await query.trashWindow(.init(after: last?.ordinal, limit: limit, scope: scope)).rows
    }
}
