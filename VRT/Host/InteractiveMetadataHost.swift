import Combine
import MapKit
import SuwopShell
import SwiftUI

/// Actual Core + local SQLite persistence; only PhotoKit metadata I/O is synthetic.
@MainActor final class MetadataAcceptanceFixture: ObservableObject {
    @Published private(set) var editor: (model: LibraryModel, target: MetadataTarget)?
    @Published private(set) var writes = 0
    @Published private(set) var failure: String?
    private var facts = AssetMetadata(caption: "", keywords: ["海"], rating: 0)
    private var asset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "metadata-generated", assetID: "generated-metadata"),
        name: "生成メタデータ.JPG",
        capturedAt: Date(timeIntervalSince1970: 10),
        revision: "initial",
        resources: [
            PhotoResource(
                id: "original",
                name: "generated.JPG",
                role: .image,
                sha1: String(repeating: "1", count: 40),
                bytes: 12
            ),
        ],
        inventoryComplete: true
    )
    private let root = FileManager.default.temporaryDirectory.appendingPathComponent("metadata-acceptance-\(UUID())")
    private var shell: AppleShell?

    func prepare(restarting: Bool = false) async {
        failure = nil
        editor = nil
        do { try await start(restarting: restarting) } catch {
            failure = error.userFacingMessage
            print("METADATA_FIXTURE_FAILED: \(error.userFacingMessage)")
        }
    }

    private func start(restarting: Bool) async throws {
        let native = try AppleShell(root: root)
        shell = native
        let runtime = try RustRuntime(root: root)
        let library = LibraryModel(
            runtime: runtime,
            shell: native,
            thumbnailEffect: { _, _ in SnapshotLibraryFixture.image(index: 0) },
            executeEffect: { [weak self] operation, context in
                guard let self else { throw CancellationError() }
                return try await execute(operation, context: context, shell: native)
            }
        )
        try await drain(runtime, shell: native, event: .object([
            "type": .string("initialize"),
            "scope": .string(asset.key.scope),
        ]))
        // Startup intentionally invalidates persisted catalog permissions. Reach
        // the editor through a real refresh + ordinary Core projection instead
        // of treating the saved full-access snapshot as a renewed grant.
        try await drain(runtime, shell: native, event: .object([
            "type": .string("refresh"),
            "permission": .bool(false),
            "now": .number(Date().timeIntervalSince1970),
        ]))
        let snapshot = try await runtime.snapshot()
        if let error = snapshot.view.error {
            throw SuwopError(error)
        }
        library.publish(snapshot)
        guard let photo = try? await library.loadFixturePhoto(),
              let target = library.metadataTargets(photo).first,
              target.keys == [asset.key], target.disabledReason == nil,
              try await runtime.query.assetRecord(.init(key: asset.key)).asset != nil
        else { throw SuwopError("Core refresh did not admit the generated ordinary metadata target.") }
        // Match the editor sheet's item lifetime. Publishing the edit can
        // invalidate the viewer detail while this editor is still on screen.
        editor = (library, target)
    }

    private func drain(_ runtime: RustRuntime, shell: AppleShell, event: JSONValue) async throws {
        let requests = try await runtime.update(event)
        try await EffectBatch.drain(
            requests,
            context: shell.beginWorkflow(),
            execute: { [weak self] operation, context in
                guard let self, let context else { throw CancellationError() }
                return try await execute(operation, context: context, shell: shell)
            },
            resolve: { reply in try await runtime.resolve(id: reply.id, value: reply.value, error: reply.failure) }
        )
    }

    private func execute(
        _ operation: ShellOperation,
        context: ContentPresentationContext,
        shell: AppleShell
    ) async throws -> JSONValue {
        switch operation.type {
        case "appleMetadataObserve":
            let keys = try (operation.data ?? .null)["keys"].decode([AssetKey].self)
            guard keys == [asset.key] else { throw SuwopError("Unexpected generated metadata observation.") }
            try context.requireCurrent(sourceKeys: keys)
            _ = try await shell.ordinaryContent.validate(keys: keys, context: context)
            return try .from([AppleDescription(asset: asset, metadata: facts)])
        case "appleMetadataBatchVerified":
            guard let data = operation.data else { throw CancellationError() }
            let members = try data["members"].decode([AppleMetadataMember].self)
            guard members.count == 1, let member = members.first,
                  member.before.key == asset.key, member.before.revision == asset.revision
            else { throw CancellationError() }
            try context.requireCurrent(sourceKeys: [asset.key])
            _ = try await shell.ordinaryContent.validate(keys: [asset.key], context: context)
            // The history UI withholds active intents. Check the committed
            // row for this generated source before simulating a native write.
            let disk = try FixtureCatalog(root: root, appleScope: asset.key.scope)
            guard let record = (disk.rows(1) as [MetadataRecord]).first,
                  record.outcome == .submittedUnknown, record.keys == [asset.key],
                  record.before.first?.asset.revision == member.before.revision
            else {
                throw SuwopError("Native mutation did not have durable intent")
            }
            apply(member.change)
            writes += 1
            asset.revision = "revision-\(writes)"
            return try .from([AppleDescription(asset: asset, metadata: facts)])
        case "appleScanOpen":
            return try .from(LibrarySnapshot(provider: .apple, scope: asset.key.scope, assets: [asset], access: .full))
        default: return try await shell.execute(operation, context: context)
        }
    }

    private func apply(_ change: MetadataChange) {
        switch change.action {
        case .setCapturedAt: asset.capturedAt = change.capturedAt
        case .setLocation, .removeLocation:
            asset.latitude = change.location?.latitude
            asset.longitude = change.location?.longitude
        case .setRating: facts.rating = change.rating
        case .setCaption: facts.caption = change.caption
        case .editKeywords:
            facts.keywords = (facts.keywords ?? []).filter { !change.removedKeywords.contains($0) }
                + change.addedKeywords
        }
    }
}

struct InteractiveMetadataHost: View {
    @StateObject private var fixture = MetadataAcceptanceFixture()
    var body: some View {
        Group {
            if let editor = fixture.editor {
                MetadataAcceptanceContent(fixture: fixture, model: editor.model, target: editor.target)
                    .id(ObjectIdentifier(editor.model))
            } else if let failure = fixture.failure {
                Text(failure).accessibilityIdentifier("metadataFixtureFailure")
            } else {
                ProgressView("生成メタデータを準備")
            }
        }
        .environment(\.dynamicTypeSize, VRTLaunch.arguments.contains("--large-text") ? .accessibility3 : .large)
        .task { await fixture.prepare() }
    }
}

private struct MetadataAcceptanceContent: View {
    @ObservedObject var fixture: MetadataAcceptanceFixture
    @ObservedObject var model: LibraryModel
    let target: MetadataTarget

    @State private var persistedDescription: String?

    /// The witness must not compete with the editor for the history page or
    /// mistake a missing row for a successful undo to an empty description.
    private func readDescription() async {
        guard let query = model.query else { return }
        let entry = try? await query.journalPage(.init(family: .metadata, limit: 1)).first
        guard !Task.isCancelled, model.query === query else { return }
        guard let entry, case let .metadata(record) = entry.record, record.outcome == .verifiedApplied,
              let value = record.after.first?.values.description
        else {
            persistedDescription = nil
            return
        }
        // Keep the saved caption verbatim for the same flow on both revisions.
        // A verified restore to an empty string still needs a visible witness.
        persistedDescription = record.restores == nil ? value : "restored=\(value)"
    }

    var body: some View {
        VStack {
            PhotoMetadataEditor(target: target, model: model, placeSearch: { _ in
                let item = MKMapItem(location: CLLocation(latitude: 35.6812, longitude: 139.7671), address: nil)
                item.name = "生成した場所"
                return [item]
            })
            Text("Coreの通常写真と保存先を確認済み").task(id: model.catalogSeq) { await readDescription() }
                .accessibilityIdentifier("metadataFixtureReady")
            Text("nativeWrites=\(fixture.writes)").accessibilityIdentifier("metadataNativeWrites")
            if let persistedDescription {
                Text(persistedDescription)
                    .accessibilityIdentifier("metadataPersistedDescription")
            }
            Button("永続記録から再起動") {
                Task { await fixture.prepare(restarting: true) }
            }
            .accessibilityIdentifier("restartMetadataFixture")
        }
    }
}
