import SuwopShell
import SwiftUI

struct PhotoSearchView: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String
    /// Whether this tab is in front. A tab stays mounted once visited.
    let presented: Bool
    @Binding var selecting: Bool
    let open: (ViewerRequest) -> Void
    @State private var search = PhotoSearch()
    @State private var suggestions = SuggestionReads()
    @State private var navigation = GalleryNavigation()
    @State private var relatedNavigation = GalleryNavigation()
    @State private var album: AlbumKey?
    @State private var showsAnalysis = false
    @State private var saving: SavedSearch?
    @FocusState private var typing: Bool
    @Environment(\.scenePhase) private var scenePhase

    private var visible: Bool {
        presented && scenePhase == .active
    }

    var body: some View {
        NavigationStack {
            content
                .scrollDismissesKeyboard(.immediately)
                .navigationTitle("検索")
                .leadingTitle()
                .toolbar { toolbar }
                .safeAreaBar(edge: .bottom) {
                    LibraryBar(model: model, selecting: selecting, spec: { search.answer?.spec }, open: open)
                }
                .tabBarHidden(selecting)
                .navigationDestination(item: $album) { AlbumDetailView(model: model, key: $0) }
                .navigationDestination(isPresented: $showsAnalysis) {
                    if let semantic = model.semanticSearch {
                        ContentAnalysisView(semantic: semantic)
                    }
                }
        }
        .searchable(text: $search.typed, tokens: $search.tokens, prompt: "例：去年の夏の海") {
            Label($0.title, systemImage: $0.symbol)
        }
        .searchFocused($typing)
        .searchPresentationToolbarBehavior(.avoidHidingContent)
        .onSubmit(of: .search) { search.remember() }
        .onChange(of: search.answer?.window == nil) { _, isEmpty in
            if isEmpty {
                selecting = false
            }
        }
        .onChange(of: search.answer?.request) { _, _ in
            if selecting {
                model.clearGallerySelection()
            }
        }
        .task { model.loadAlbums() }
        .onReceive(LocalDay.changes) { _ in search.followDay() }
        .onChange(of: visible) { _, _ in search.followDay() }
        .task(id: search.request(for: model)) { await search.answer(search.request(for: model), library: model) }
        .modifier(SearchCandidateReading(model: model, search: search, reads: suggestions, visible: visible))
        .task(id: model.catalogSeq) { await search.refreshRelated(library: model) }
        .task(id: model.catalogSeq) { await search.refreshOutline(library: model) }
        .sheet(item: $saving) { SavedSearchEditor(model: model, title: "検索を保存", search: $0) }
        .background {
            if let semantic = model.semanticSearch {
                RelatedPhotoSearch(semantic: semantic, search: search, visible: visible)
            }
        }
        .onChange(of: visible, initial: true) { _, visible in presentContentSearch(visible) }
        .onAppear { presentContentSearch(visible) }
        .onDisappear { presentContentSearch(false) }
    }

    private func presentContentSearch(_ presented: Bool) {
        model.semanticSearch?.presentContentSearch(sceneID: sceneID, presented: presented)
    }

    @ViewBuilder private var content: some View {
        if let failure = search.failure {
            ContentUnavailableView {
                Label("検索できません", systemImage: "exclamationmark.magnifyingglass")
            } description: { Text(failure) } actions: { Button("再試行") { search.retry() } }
        } else if let answer = search.answer, let window = answer.window {
            results(answer, window: window)
        } else {
            SearchSuggestions(model: model, search: search, reads: suggestions) { showsAnalysis = true }
        }
    }

    private func results(_ answer: PhotoSearch.Answer, window: PhotoWindow) -> some View {
        WindowedPhotoGrid(
            model: model,
            window: window,
            selecting: selecting,
            beginSelection: { selecting = true },
            navigation: navigation,
            showsEmptyMessage: false,
            tap: { tap($0, among: .matching(answer.spec), navigation: navigation) },
            header: { metrics, show in
                SearchResultHeader(
                    model: model,
                    search: search,
                    suggestions: suggestions,
                    answer: answer,
                    metrics: metrics,
                    navigation: relatedNavigation,
                    show: show,
                    selecting: selecting,
                    beginSelection: { selecting = true },
                    openRelated: { tap($0, among: .listed(search.related), navigation: relatedNavigation) },
                    openAlbum: {
                        finishTyping()
                        album = $0
                    },
                    openAnalysis: { showsAnalysis = true }
                )
            }
        )
    }

    private func tap(
        _ tile: PhotoTile, among source: ViewerRequest.Source, navigation: GalleryNavigation
    ) {
        if selecting {
            model.select(tile, selected: !tile.selected)
        } else {
            finishTyping()
            open(ViewerRequest(tile, source: source, navigation: navigation))
        }
    }

    /// A field that is still focused brings its keyboard back over the results.
    private func finishTyping() {
        search.remember()
        typing = false
    }

    private func foundPhotos(_ window: PhotoWindow) -> Bool {
        window.layout?.total != 0 || !search.related.isEmpty
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        if let window = search.answer?.window, selecting || foundPhotos(window) {
            GallerySelectionToolbar(
                model: model,
                window: { window },
                related: search.relatedIsCurrent ? search.related : [],
                selecting: $selecting
            )
        }
        if !search.phrase.isEmpty, !selecting {
            ToolbarItem(placement: .primaryAction) {
                Button("検索を保存", systemImage: "bookmark") {
                    saving = SavedSearch(name: search.phrase.title, phrase: search.phrase, sort: search.sort)
                }.accessibilityIdentifier("saveSearch")
            }
        }
        if model.semanticSearch != nil, !selecting {
            ToolbarItem(placement: .primaryAction) {
                Button("解析の設定", systemImage: "sparkle.magnifyingglass") { showsAnalysis = true }
                    .accessibilityIdentifier("contentAnalysis")
            }
        }
    }
}

/// Follows the analysis state, which changes with every analyzed photo, without redrawing the results.
private struct RelatedPhotoSearch: View {
    private struct Request: Hashable {
        let answer: PhotoSearch.Request?
        let ready: Bool
    }

    @ObservedObject var semantic: SemanticSearchModel
    let search: PhotoSearch
    let visible: Bool

    var body: some View {
        let ready = visible && semantic.canSearch
        Color.clear.task(id: Request(answer: search.answer?.request, ready: ready)) {
            if visible {
                await search.relate(using: semantic)
            }
        }
    }
}
