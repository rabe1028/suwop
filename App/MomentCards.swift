import SuwopShell
import SwiftUI

struct Moments {
    static let shown: Int64 = 12
    var groups: [MomentKind: [RecordGroupSummary]] = [:]
    var today = Date.now
}

extension View {
    func readsMoments(
        _ moments: Binding<Moments>, of model: LibraryModel, shown: [CollectionSection]
    ) -> some View {
        func reading(_ kind: MomentKind, for section: CollectionSection) -> MomentReading {
            MomentReading(
                model: model,
                kind: kind,
                limit: Moments.shown,
                isShown: shown.contains(section),
                groups: Binding(
                    get: { moments.wrappedValue.groups[kind] ?? [] },
                    set: { moments.wrappedValue.groups[kind] = $0 }
                ),
                today: moments.today
            )
        }
        return modifier(reading(.days, for: .days))
            .modifier(reading(.memories, for: .memories))
            .modifier(reading(.trips, for: .trips))
    }
}

struct MomentSection: View {
    let model: LibraryModel
    let kind: MomentKind
    let moments: Moments
    let sceneID: String

    private var groups: [RecordGroupSummary] {
        moments.groups[kind] ?? []
    }

    var body: some View {
        if !groups.isEmpty {
            section
        }
    }

    private var section: some View {
        ScreenSection(title: kind.title) {
            if groups.count >= Moments.shown {
                NavigationLink("すべて表示") { MomentsScreen(model: model, kind: kind, sceneID: sceneID) }
                    .accessibilityIdentifier("allMoments-\(kind.rawValue)")
            }
        } content: {
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: 12) {
                    ForEach(groups, id: \.identifier) { group in
                        MomentCard(model: model, kind: kind, group: group, now: moments.today, sceneID: sceneID)
                            .frame(width: 150)
                    }
                }.scrollTargetLayout()
            }
            .scrollIndicators(.hidden)
            .scrollTargetBehavior(.viewAligned)
            .scrollClipDisabled()
        }
    }
}

struct MomentsScreen: View {
    @ObservedObject var model: LibraryModel
    let kind: MomentKind
    let sceneID: String
    @State private var groups: [RecordGroupSummary] = []
    @State private var today = Date.now

    var body: some View {
        ScrollView {
            ReadableGrid(narrowest: 150, spacing: 12, rowSpacing: 20) {
                ForEach(groups, id: \.identifier) { group in
                    MomentCard(model: model, kind: kind, group: group, now: today, sceneID: sceneID)
                }
            }.padding(16)
        }
        .navigationTitle(kind.title)
        .inlineTitle()
        .modifier(MomentReading(model: model, kind: kind, limit: kind.most, groups: $groups, today: $today))
    }
}

private struct MomentCard: View {
    let model: LibraryModel
    let kind: MomentKind
    let group: RecordGroupSummary
    let now: Date
    let sceneID: String

    var body: some View {
        let label = MomentLabel(group, now: now)
        NavigationLink {
            PhotoListScreen(
                model: model,
                title: label.title,
                spec: .records(group.group),
                sceneID: sceneID,
                canBeWithdrawn: true
            )
        } label: {
            CoverCard(model: model, cover: group.cover, title: label.title, detail: label.detail)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("moment-\(kind.rawValue)-\(group.identifier)")
    }
}

private struct MomentReading: ViewModifier {
    private struct Reading: Equatable {
        let catalog: Int64
        let today: Date
        let isShown: Bool
    }

    private static let dayChanged = NotificationCenter.default
        .publisher(for: .NSCalendarDayChanged).receive(on: RunLoop.main)

    @ObservedObject var model: LibraryModel
    let kind: MomentKind
    let limit: Int64
    var isShown = true
    @Binding var groups: [RecordGroupSummary]
    @Binding var today: Date

    func body(content: Content) -> some View {
        content
            .task(id: Reading(catalog: model.catalogSeq, today: today, isShown: isShown)) {
                await model.showMoments(kind, limit: limit, now: today, isShown: isShown, in: $groups)
            }
            .onReceive(Self.dayChanged) { _ in today = .now }
    }
}

extension LibraryModel {
    /// Photos can be hidden or protected while a section is, so its old cards must not come back with it.
    func showMoments(
        _ kind: MomentKind, limit: Int64, now: Date, isShown: Bool, in groups: Binding<[RecordGroupSummary]>
    ) async {
        guard isShown else { return groups.wrappedValue = [] }
        // A scan publishes many times, and trips look at every photo with a location.
        if !groups.wrappedValue.isEmpty {
            try? await Task.sleep(for: .milliseconds(500))
        }
        guard !Task.isCancelled else { return }
        await reading { query in
            let read = try await kind.read(query, limit: limit, now: now)
            try Task.checkCancellation()
            groups.wrappedValue = read
        }
    }
}
