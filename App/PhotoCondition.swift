import SuwopShell

/// One thing people ask of the photos on screen, in the words they chose it by.
enum PhotoCondition: Hashable, Codable {
    case favorite
    case edited
    case withoutAlbum
    case kind(MediaKind)
    case unrated
    case rating(atLeast: Int64)
    case keyword(String)
    case person(id: String, scope: String, name: String)
    case label(SceneLabel)

    static let ratings: [Self] = (1 ... 5).reversed().map { .rating(atLeast: $0) } + [.unrated]

    var isRating: Bool {
        switch self {
        case .unrated, .rating: true
        default: false
        }
    }

    var title: String {
        switch self {
        case .favorite: "お気に入り"
        case .edited: "編集済み"
        case .withoutAlbum: "アルバム未所属"
        case let .kind(kind): kind.title
        case .unrated: "評価なし"
        case .rating(atLeast: 5): "星 5"
        case let .rating(stars): "星 \(stars) 以上"
        case let .keyword(word): word
        case let .person(_, _, name): name
        case let .label(label): label.title
        }
    }

    var symbol: String {
        switch self {
        case .favorite: "heart.fill"
        case .edited: "slider.horizontal.3"
        case .withoutAlbum: "rectangle.stack.badge.minus"
        case let .kind(kind): kind.symbol
        case .unrated: "star"
        case .rating: "star.fill"
        case .keyword: "tag"
        case .person: "person.crop.circle"
        case let .label(label): label.symbol
        }
    }
}

extension [PhotoCondition] {
    /// A photo has one rating, so another choice takes the place of the first.
    var rating: PhotoCondition? {
        get { first(where: \.isRating) }
        set {
            removeAll(where: \.isRating)
            if let newValue {
                append(newValue)
            }
        }
    }

    var kinds: [MediaKind] {
        compactMap {
            if case let .kind(kind) = $0 {
                return kind
            }
            return nil
        }
    }

    var keywords: [String] {
        compactMap {
            if case let .keyword(word) = $0 {
                return word
            }
            return nil
        }
    }

    subscript(contains condition: PhotoCondition) -> Bool {
        get { contains(condition) }
        set {
            guard newValue != contains(condition) else { return }
            if !newValue {
                removeAll { $0 == condition }
            } else if condition.isRating {
                rating = condition
            } else {
                append(condition)
            }
        }
    }
}

extension PhotoConditions {
    /// Nil asks for every photo.
    init?(_ chosen: [PhotoCondition], hidingScreenshots: Bool = false) {
        guard !chosen.isEmpty || hidingScreenshots else { return nil }
        self.init(hideScreenshots: hidingScreenshots ? true : nil)
        chosen.forEach { require($0) }
    }

    private mutating func require(_ condition: PhotoCondition) {
        switch condition {
        case .favorite: favorite = true
        case .edited: edited = true
        case .withoutAlbum: withoutAlbum = true
        case let .kind(kind): kinds.append(kind)
        case .unrated: ratings.append(0)
        case let .rating(stars): minimumRating = stars
        case let .keyword(word): keywords.append(word)
        case let .person(id, scope, _): people.append(PersonKey(id: id, scope: scope))
        case let .label(label): labels.append(label)
        }
    }
}
