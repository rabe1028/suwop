import SuwopShell
import SwiftUI
import UIKit

/// The actual Gallery and Rust catalog run against a finite synthetic native inventory.
/// No user library, network service or native mutation is accessed.
@MainActor final class OrganizationUIFixture: ObservableObject {
    enum Inventory: String { case separate, merged, split, revoked }
    static let scope = "organization-ui-fixture"
    @Published var inventory: Inventory = .separate
    @Published private(set) var favoriteKeys = "none"
    @Published private(set) var favoriteWrites = 0
    @Published private(set) var failure: String?
    @Published private(set) var model: LibraryModel?
    @Published private(set) var nativeContentSize = "pending"
    private(set) var fullScanCount = 0
    private(set) var previewScanCount = 0
    private var journal: JSONValue = .null
    private var favorites: Set<String> = []
    private var previewRevoked = false

    private func asset(_ id: String) -> StoredAsset {
        let current = Calendar.current.dateComponents([.month, .day], from: Date())
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let captured = calendar.date(from: DateComponents(year: 2020, month: current.month, day: current.day, hour: 12))
        let revision = "revision-\(id)-\(id == "b" && inventory == .merged ? "merged" : "separate")"
        return StoredAsset(
            appleVisibility: .visible,
            key: AssetKey(provider: .apple, scope: Self.scope, assetID: id),
            name: id == "a" ? "ALPHA-PRIVATE.JPG" : "BRAVO-PRIVATE.JPG",
            capturedAt: captured,
            revision: revision,
            resources: [
                PhotoResource(
                    id: "original",
                    name: "\(id).jpg",
                    role: .image,
                    sha1: String(repeating: id == "a" || inventory == .merged ? "a" : "b", count: 40),
                    bytes: 200
                ),
            ],
            isFavorite: favorites.contains(id),
            latitude: 35.12,
            longitude: 139.12
        )
    }

    private var assets: [StoredAsset] {
        inventory == .revoked ? [] : [asset("a"), asset("b")]
    }

    func start() async {
        guard model == nil else { return }
        do {
            nativeContentSize = try OrganizationFixtureTraits.apply(
                largeText: CommandLine.arguments.contains("--large-text")
            )
            if CommandLine.arguments.contains("--organization-merged") {
                inventory = .merged
            }
            let library = try LibraryModel(
                runtime: RustRuntime(),
                shell: AppleShell(),
                initialAppleAuthorization: .authorized,
                thumbnailEffect: { [weak self] _, preview in
                    if preview, CommandLine.arguments.contains("--revoke-on-preview"), self?.previewRevoked == false {
                        self?.previewRevoked = true
                        Task { @MainActor in self?.change(.revoked) }
                    }
                    return Self.raster()
                },
                executeEffect: { [weak self] operation, _ in
                    guard let self else { throw CancellationError() }
                    return try execute(operation)
                }
            )
            library.send(["type": .string("initialize"), "scope": .string(Self.scope)])
            await library.untilSettled()
            library.refresh()
            await library.untilSettled()
            model = library
        } catch { failure = error.localizedDescription }
    }

    func change(_ value: Inventory) {
        inventory = value
        model?.refresh()
    }

    private func execute(_ operation: ShellOperation) throws -> JSONValue {
        switch operation.type {
        case "readState": return journal
        case "persist": journal = operation.data ?? .null
            return .null
        case "appleScan":
            if case .null = (operation.data ?? .null)["previewLimit"] {
                fullScanCount += 1
            } else {
                previewScanCount += 1
            }
            return try .from(LibrarySnapshot(
                provider: .apple,
                scope: Self.scope,
                assets: assets,
                access: inventory == .revoked ? .unavailable : .full
            ))
        case "appleAlbums": return try .from(AlbumSnapshot(access: .full, provider: .apple, scope: Self.scope))
        case "appleFavorite":
            let keys = try (operation.data ?? .null)["expected"].decode([AppleFavoriteWitness].self).map(\.key)
            let value = try (operation.data ?? .null)["value"].decode(Bool.self)
            favoriteWrites += 1
            favoriteKeys = keys.map(\.assetID).sorted().joined(separator: ",")
            for key in keys {
                if value {
                    favorites.insert(key.assetID)
                } else {
                    favorites.remove(key.assetID)
                }
            }
            return try .from(assets.filter { keys.contains($0.key) })
        default: throw SuwopError("Unexpected organization UI fixture effect: \(operation.type)")
        }
    }

    private static func raster() -> UIImage {
        UIGraphicsImageRenderer(size: CGSize(width: 80, height: 60)).image { context in
            UIColor.systemTeal.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 80, height: 60))
        }
    }
}

@MainActor struct InteractiveOrganizationHost: View {
    private static let selectionTransitions: [OrganizationUIFixture.Inventory] = [
        .merged, .split, .merged, .split, .revoked, .separate,
    ]
    private let usesSelectionTransitions = CommandLine.arguments.contains("--gallery-selection-transitions")
    @StateObject private var fixture = OrganizationUIFixture()
    @State private var selectionTransitionIndex = 0
    @State private var selectionTransitionReceipt = ""
    @State private var advancingSelectionTransition = false

    var body: some View {
        VStack(spacing: 0) {
            if usesSelectionTransitions, selectionTransitionIndex < Self.selectionTransitions.count {
                Button("検証の操作", action: advanceSelectionTransition)
                    .accessibilityIdentifier("fixtureAdvanceSelectionInventory")
                    .disabled(fixture.model == nil || advancingSelectionTransition)
            } else {
                Menu("検証の操作") {
                    Button("原本を一致") { fixture.change(.merged) }.accessibilityIdentifier("fixtureMerge")
                    Button("原本を分離") { fixture.change(.split) }.accessibilityIdentifier("fixtureSplit")
                    Button("権限を取消") { fixture.change(.revoked) }.accessibilityIdentifier("fixtureRevoke")
                    Button("権限を復元") { fixture.change(.separate) }.accessibilityIdentifier("fixtureRestore")
                }.accessibilityIdentifier("organizationFixtureActions")
            }
            Text(fixture.nativeContentSize).font(.caption)
                .accessibilityIdentifier("fixtureNativeContentSize")
                .accessibilityValue(selectionTransitionReceipt, isEnabled: usesSelectionTransitions)
            Text(fixture.favoriteKeys).font(.caption).accessibilityIdentifier("fixtureFavoriteKeys")
            Text("\(fixture.favoriteWrites)").font(.caption).accessibilityIdentifier("fixtureFavoriteWrites")
            if let model = fixture.model {
                OrganizationFixtureGallery(model: model)
            } else if let failure = fixture.failure {
                Text(failure).accessibilityIdentifier("organizationFixtureFailure")
            } else {
                ProgressView()
            }
        }
        .environment(\.dynamicTypeSize, CommandLine.arguments.contains("--large-text") ? .accessibility3 : .large)
        .task { await fixture.start() }
    }

    private func advanceSelectionTransition() {
        guard !advancingSelectionTransition, let model = fixture.model,
              selectionTransitionIndex < Self.selectionTransitions.count else { return }
        let inventory = Self.selectionTransitions[selectionTransitionIndex]
        let receipt = "\(selectionTransitionIndex + 1):\(inventory.rawValue)"
        advancingSelectionTransition = true
        Task {
            await model.untilSettled()
            guard !Task.isCancelled else { return }
            let previousScans = fixture.fullScanCount
            let previousPreviews = fixture.previewScanCount
            fixture.change(inventory)
            await model.untilSettled()
            let fullScans = fixture.fullScanCount - previousScans
            let previews = fixture.previewScanCount - previousPreviews
            let details = "\(receipt):full=\(fullScans):preview=\(previews)"
            guard !Task.isCancelled, model.errorMessage == nil, fullScans == 1 else {
                selectionTransitionReceipt = "failed:\(details)"
                return
            }
            selectionTransitionIndex += 1
            selectionTransitionReceipt = details
            advancingSelectionTransition = false
        }
    }
}

private struct OrganizationFixtureGallery: View {
    @ObservedObject var model: LibraryModel
    var body: some View {
        VStack(spacing: 0) {
            Text(model.isBusy ? "busy" : "ready").font(.caption).accessibilityIdentifier("fixtureStatus")
            if CommandLine.arguments.contains("--start-at-organization-browser") {
                GalleryView(organizationFixtureModel: model)
            } else {
                GalleryView(model: model)
            }
        }
    }
}
