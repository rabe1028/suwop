import SuwopShell
import SwiftUI

extension PersonSummary {
    var title: String {
        name.isEmpty ? "名前のない人物" : name
    }

    var photos: BrowserOptions {
        .init(conditions: PhotoConditions(people: [key]), filter: .all, query: "", sort: .newest)
    }
}

@MainActor func personPage(
    _ query: LibraryQuery,
    after last: PersonSummary?,
    limit: Int64
) async throws -> [PersonSummary] {
    try await query.people(.init(after: last?.cursor, limit: limit))
}

struct PeopleSection: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String
    @State private var pages = RowPages<PersonSummary>(size: 12)

    var body: some View {
        ScreenSection(title: "人物") {
            if !pages.rows.isEmpty {
                NavigationLink("すべて表示") { PeopleScreen(model: model, sceneID: sceneID) }
                    .accessibilityIdentifier("allPeople")
            }
        } content: {
            if pages.rows.isEmpty {
                PeopleNote()
            } else {
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 12) {
                        ForEach(pages.rows, id: \.cursor.id) { person in
                            PersonCard(model: model, person: person, sceneID: sceneID).frame(width: 150)
                        }
                    }.scrollTargetLayout()
                }
                .scrollIndicators(.hidden)
                .scrollTargetBehavior(.viewAligned)
                .scrollClipDisabled()
            }
        }
        .modifier(PeopleReading(model: model, pages: pages))
    }
}

struct PeopleScreen: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String
    @State private var pages = RowPages<PersonSummary>(size: 60)

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                ReadableGrid(narrowest: 150, spacing: 12, rowSpacing: 20) {
                    ForEach(pages.rows, id: \.cursor.id) { PersonCard(model: model, person: $0, sceneID: sceneID) }
                    MoreRows(model: model, pages: pages, read: personPage)
                }
                PeopleNote()
            }.padding(16)
        }
        .navigationTitle("人物")
        .inlineTitle()
        .modifier(PeopleReading(model: model, pages: pages))
    }
}

private struct PeopleReading: ViewModifier {
    @ObservedObject var model: LibraryModel
    let pages: RowPages<PersonSummary>

    func body(content: Content) -> some View {
        content.task(id: model.catalogSeq) {
            // A scan publishes many times, and counting looks at every photo with a person.
            if !pages.rows.isEmpty {
                try? await Task.sleep(for: .milliseconds(500))
            }
            guard !Task.isCancelled else { return }
            await model.reload(pages, personPage)
        }
    }
}

private struct PeopleNote: View {
    var body: some View {
        Text("Immich が分類した人物を表示します。Apple Photos で付けた人物の名前は、ほかのアプリからは読み取れません。")
            .font(.subheadline).foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

struct PersonCard: View {
    let model: LibraryModel
    let person: PersonSummary
    let sceneID: String

    var body: some View {
        NavigationLink {
            PersonScreen(model: model, person: person, sceneID: sceneID)
        } label: {
            CoverCard(
                model: model, cover: person.cover, title: person.title, detail: "\(person.count.formatted()) 枚"
            )
        }
        .buttonStyle(.plain)
        .pinnable(.person(person.key))
        .accessibilityIdentifier("person-\(person.key.id)")
    }
}

private struct PersonScreen: View {
    @ObservedObject var model: LibraryModel
    @State private var person: PersonSummary?
    private let key: PersonKey
    private let sceneID: String

    init(model: LibraryModel, person: PersonSummary, sceneID: String) {
        self.model = model
        key = person.key
        self.sceneID = sceneID
        _person = State(initialValue: person)
    }

    var body: some View {
        Group {
            if let person {
                PhotoListScreen(
                    model: model, title: person.title, spec: person.photos, sceneID: sceneID, canBeWithdrawn: true
                )
            } else {
                ScrollView { OrganizationUnavailableContent(title: "この人物を表示できません") }
                    .navigationTitle("写真")
            }
        }
        .task(id: model.catalogSeq) {
            await model.reading { query in
                let found = try await query.people(.init(keys: [key], limit: 1)).first
                try Task.checkCancellation()
                person = found
            }
        }
    }
}
