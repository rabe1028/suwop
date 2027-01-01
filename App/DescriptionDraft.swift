import SuwopShell

/// Apple Photos keeps a caption of its own beside the description that only this app knows.
enum DescriptionPlace: Hashable {
    case provider, app
}

struct DescriptionDraft: Equatable {
    /// Nil while saving could replace a text that nobody has seen.
    private(set) var current: String?
    var text: String
    /// The stored text changed under what was typed.
    private(set) var isOvertaken = false
    private var seen: String

    init(current: String?) {
        self.current = current
        text = current ?? ""
        seen = text
    }

    var change: String? {
        current == nil || text == current ? nil : text
    }

    mutating func saved(_ text: String) {
        current = text
        seen = text
        isOvertaken = false
    }

    mutating func discard() {
        self = Self(current: current)
    }

    mutating func follow(_ next: String?) {
        guard text != seen, next != text else {
            self = Self(current: next)
            return
        }
        current = next
        if let next, next != seen {
            seen = next
            isOvertaken = true
        }
    }
}

struct DescriptionSource: Equatable {
    var provider: String?
    var app: String?
    var issue: DescriptionIssue?
    /// False when a copy may not be shown, so its texts can be neither read nor replaced.
    var isListed: Bool

    init(_ target: MetadataTarget, in descriptions: [PhotoDescription]) {
        let found = descriptions.first { $0.target == target.id }
        isListed = found != nil
        guard let found else { return }
        issue = found.issue
        if issue == nil {
            provider = target.provider == .apple ? found.caption : found.draft
        }
        if target.provider == .apple {
            app = found.appDescription ?? ""
        }
    }
}

struct DescriptionDrafts: Equatable {
    var place: DescriptionPlace
    var provider: DescriptionDraft
    var app: DescriptionDraft
    private(set) var issue: DescriptionIssue?
    private(set) var isListed: Bool
    /// The storage was read in full and the text is still cut.
    private(set) var isTooLong = false

    init(_ source: DescriptionSource) {
        place = source.provider == nil && source.app != nil ? .app : .provider
        provider = DescriptionDraft(current: source.provider)
        app = DescriptionDraft(current: source.app)
        issue = source.issue
        isListed = source.isListed
    }

    var selected: DescriptionDraft {
        get { place == .provider ? provider : app }
        set {
            if place == .provider {
                provider = newValue
            } else {
                app = newValue
            }
        }
    }

    /// The text of this app, while it could become the caption and is not there yet.
    var captionSuggestion: String? {
        guard place == .provider, provider.current != nil, let text = app.current,
              !text.allSatisfy(\.isWhitespace), text != provider.text
        else { return nil }
        return text
    }

    mutating func follow(_ source: DescriptionSource) {
        provider.follow(source.provider)
        app.follow(source.app)
        issue = source.issue
        isListed = source.isListed
        isTooLong = isTooLong && issue == .truncated
    }

    mutating func finishedReading() {
        isTooLong = issue == .truncated
    }

    mutating func discard() {
        provider.discard()
        app.discard()
    }

    func edit(for target: MetadataTarget) -> MetadataEdit? {
        selected.change.map {
            target.provider == .apple && place == .provider
                ? .caption(.init(text: $0)) : .description(.init(text: $0))
        }
    }
}

extension DescriptionDrafts {
    /// Why the chosen text cannot be edited.
    var obstacle: String? {
        guard selected.current == nil else { return nil }
        guard isListed else { return "この保存先の説明を確認できません。見えていない説明を消さないように、ここでは編集できません。" }
        return switch issue {
        case .truncated where isTooLong:
            "説明が16 KiB（日本語で約5,400文字）を超えるため、全文を読み込めません。残りを消さないように、ここでは編集できません。"
        case .truncated: "説明が長く、先頭だけを読み込んでいます。残りを消さないように、全文を読み込んでから編集してください。"
        case .varies: "コピーごとに説明が違います。まとめて置き換えないように、ここでは編集できません。"
        case .unread, nil: "この保存先の説明をまだ読み込んでいません。見えていない説明を消さないように、読み込んでから編集してください。"
        }
    }

    var canRead: Bool {
        isListed && place == .provider
    }
}

extension MetadataEdit {
    var changesDescription: Bool {
        switch self {
        case .description, .caption: true
        default: false
        }
    }
}

extension LibraryModel {
    func detail(containing target: MetadataTarget) -> SuwopShell.PhotoInfo? {
        details.first { $0.metadataTargets.contains { $0.id == target.id && $0.keys == target.keys } }
    }

    func descriptionSource(of target: MetadataTarget) -> DescriptionSource? {
        detail(containing: target).map { DescriptionSource(target, in: $0.descriptions) }
    }

    func descriptionDrafts(of target: MetadataTarget) -> DescriptionDrafts {
        DescriptionDrafts(descriptionSource(of: target) ?? DescriptionSource(target, in: []))
    }
}
