import SuwopShell
import SwiftUI

@Observable @MainActor final class TimelineMonths {
    struct Month: Equatable {
        let first: Int
        let start: Cursor
        let unknownDate: String

        static func == (one: Self, other: Self) -> Bool {
            one.first == other.first && one.start.id == other.start.id
        }

        var title: String {
            guard let instant = start.instant else { return unknownDate }
            return Date(timeIntervalSince1970: instant).formatted(.dateTime.year().month())
        }

        var year: Int? {
            start.instant.map { Date(timeIntervalSince1970: $0).gregorianYear }
        }
    }

    private(set) var months: [Month] = []
    @ObservationIgnored private var source: PhotoWindow?
    @ObservationIgnored private var seq: Int64?

    func load(_ window: PhotoWindow) async {
        if source != window {
            source = window
            seq = nil
            months = []
        }
        let next = window.layout?.seq
        guard next != seq, let sections = try? await window.months(), !Task.isCancelled else { return }
        seq = next
        var first = 0
        months = sections.map { section in
            defer { first += Int(section.count) }
            return Month(first: first, start: section.start, unknownDate: window.spec.sort.unknownDate)
        }
    }

    func month(at index: Int) -> Month? {
        var low = 0
        var high = months.count
        while low < high {
            let middle = (low + high) / 2
            if months[middle].first <= index {
                low = middle + 1
            } else {
                high = middle
            }
        }
        return low > 0 ? months[low - 1] : nil
    }

    var years: [Month] {
        months.enumerated().filter { $0.offset == 0 || $0.element.year != months[$0.offset - 1].year }
            .map(\.element)
    }
}

extension Date {
    /// The years of a calendar with eras begin again at one.
    var gregorianYear: Int {
        Calendar(identifier: .gregorian).component(.year, from: self)
    }
}

extension EnvironmentValues {
    @Entry var timelineRest: Duration = .seconds(1.5)
}

struct TimelineScrubber: View {
    private struct Contents: Equatable {
        let shown: Bool
        let window: PhotoWindow
        let seq: Int64?
    }

    enum Target {
        case row(Int)
        case month(Cursor)
    }

    private struct Hold: Equatable {
        let grab: CGFloat
        let fraction: CGFloat
    }

    private static let thumb: CGFloat = 52
    let window: PhotoWindow
    let row: Int
    let lastRow: Int
    let moving: Bool
    let scroll: (Target) -> Void
    @Environment(\.timelineRest) private var rest
    @State private var months = TimelineMonths()
    @State private var shown = false
    @GestureState private var hold: Hold?

    private var place: CGFloat {
        min(1, max(0, CGFloat(row) / CGFloat(max(1, lastRow))))
    }

    private var fraction: CGFloat {
        hold?.fraction ?? place
    }

    private var total: Int {
        Int(window.layout?.total ?? 0)
    }

    private var month: TimelineMonths.Month? {
        month(at: fraction)
    }

    private func month(at fraction: CGFloat) -> TimelineMonths.Month? {
        months.month(at: Int(fraction * CGFloat(max(0, total - 1))))
    }

    var body: some View {
        GeometryReader { geometry in
            let track = max(1, geometry.size.height - Self.thumb)
            ZStack(alignment: .topTrailing) {
                if hold != nil {
                    years(track)
                }
                handle.offset(y: fraction * track)
                    .gesture(drag(track))
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .opacity(shown ? 1 : 0)
        .allowsHitTesting(shown)
        .animation(.easeOut(duration: 0.2), value: shown)
        .sensoryFeedback(.selection, trigger: month) { _, _ in hold != nil }
        .onChange(of: hold?.fraction) { previous, next in
            if let next {
                follow(next, from: previous ?? place)
            }
        }
        .task(id: moving || hold != nil) {
            if moving || hold != nil {
                shown = true
            } else {
                try? await Task.sleep(for: rest)
                if !Task.isCancelled {
                    shown = false
                }
            }
        }
        .task(id: Contents(shown: shown, window: window, seq: window.layout?.seq)) {
            if shown {
                await months.load(window)
            }
        }
        .accessibilityElement()
        .accessibilityLabel("写真の位置")
        .accessibilityValue(month?.title ?? "\(Int(fraction * 100))%")
        .accessibilityAdjustableAction { direction in
            let step = max(1, lastRow / 20)
            scroll(.row(min(lastRow, max(0, row + (direction == .increment ? step : -step)))))
        }
    }

    private var handle: some View {
        HStack(spacing: 10) {
            if hold != nil, let month {
                Text(month.title)
                    .font(.headline).monospacedDigit()
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .glassEffect()
            }
            Image(systemName: "chevron.up.chevron.down")
                .font(.footnote.weight(.bold)).foregroundStyle(.secondary)
                .frame(width: 32, height: 44)
                .glassEffect(.regular.interactive(), in: .capsule)
                .padding(.trailing, 6)
        }
        .frame(height: Self.thumb)
        .contentShape(.rect)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private func years(_ track: CGFloat) -> some View {
        var last = -CGFloat.infinity
        let marks: [(year: Int, y: CGFloat)] = months.years.compactMap { month in
            let y = CGFloat(month.first) / CGFloat(max(1, total)) * track + Self.thumb / 2
            guard let year = month.year, y - last >= 22 else { return nil }
            last = y
            return (year, y)
        }
        return ForEach(marks, id: \.year) { mark in
            Text(verbatim: String(mark.year))
                .font(.caption2.weight(.semibold)).monospacedDigit()
                .padding(.horizontal, 6).padding(.vertical, 2)
                .background(.regularMaterial, in: .capsule)
                .padding(.trailing, 48)
                .offset(y: mark.y - 9)
        }
    }

    private func drag(_ track: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .global).updating($hold) { value, hold, _ in
            let grab = hold?.grab ?? (place * track - value.startLocation.y)
            hold = Hold(grab: grab, fraction: min(1, max(0, (value.location.y + grab) / track)))
        }
    }

    private func follow(_ next: CGFloat, from previous: CGFloat) {
        if window.grouping == .all {
            scroll(.row(Int((next * CGFloat(lastRow)).rounded())))
        } else if let month = month(at: next), month != self.month(at: previous) {
            scroll(.month(month.start))
        }
    }
}
