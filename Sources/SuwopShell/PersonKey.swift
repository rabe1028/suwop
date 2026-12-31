extension PersonKey: Hashable {
    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.scope == rhs.scope && lhs.id == rhs.id
    }

    public func hash(into hasher: inout Hasher) {
        hasher.combine(scope)
        hasher.combine(id)
    }
}
