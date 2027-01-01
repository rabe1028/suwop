import SuwopShell

enum ImagePlace {
    case library
    case trash
}

/// Compares exact native requests with Rust's current ordinary-content projection.
@MainActor final class OrdinaryContentAccess {
    private var runtime: RustRuntime?

    func configure(runtime: RustRuntime) {
        self.runtime = runtime
    }

    func validate(
        keys: [AssetKey],
        context: ContentPresentationContext,
        expectedRevision: String? = nil,
        purpose: OrdinaryContentPurpose = .read
    ) async throws -> String? {
        try context.requireCurrent(sourceKeys: keys)
        guard let runtime else { throw CancellationError() }
        let requiresPublishedKey = switch purpose {
        case .read: true
        case .destinationReadback, .visibilityReconciliation, .selectedPresentationMetadata: false
        }
        guard requiresPublishedKey || expectedRevision?.isEmpty == false else { throw CancellationError() }
        let revision = try await runtime.ordinaryContentRevision(
            keys: keys, expectedRevision: expectedRevision, requiresPublishedKey: requiresPublishedKey
        )
        try context.requireCurrent(sourceKeys: keys)
        return revision
    }

    func validate(
        _ key: AssetKey,
        in place: ImagePlace,
        context: ContentPresentationContext,
        expectedRevision: String? = nil
    ) async throws -> String? {
        switch place {
        case .library:
            return try await validate(keys: [key], context: context, expectedRevision: expectedRevision)
        case .trash:
            try context.requireCurrent(sourceKeys: [key])
            guard let runtime else { throw CancellationError() }
            let revision = try await runtime.trashContentRevision(key: key, expectedRevision: expectedRevision)
            try context.requireCurrent(sourceKeys: [key])
            return revision
        }
    }
}
