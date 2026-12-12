import SuwopShell
import SwiftUI

@MainActor struct InteractiveAppleTrashHost: View {
    @State private var model: LibraryModel?

    @State private var photo: UnifiedPhoto?

    init() {
        _model = State(initialValue: try? Self.fixture(
            busy: VRTLaunch.arguments.contains("--busy"),
            multiple: VRTLaunch.arguments.contains("--multiple")
        ))
    }

    var body: some View {
        Group {
            if VRTLaunch.arguments.contains("--cycle-trash-states") {
                content.safeAreaInset(edge: .top) {
                    HStack {
                        Button("Busy fixture") {
                            model = try? Self.fixture(busy: true, multiple: false)
                        }.accessibilityIdentifier("trashFixtureBusy")
                        Button("Multiple fixture") {
                            model = try? Self.fixture(busy: false, multiple: true)
                        }.accessibilityIdentifier("trashFixtureMultiple")
                    }
                }
            } else {
                content
            }
        }
        .task(id: model.map(ObjectIdentifier.init)) { photo = try? await model?.loadFixturePhoto() }
        .environment(\.dynamicTypeSize, VRTLaunch.arguments.contains("--large-text") ? .accessibility3 : .large)
    }

    @ViewBuilder private var content: some View {
        if let model, VRTLaunch.arguments.contains("--pending") {
            AppleTrashView(model: model)
        } else if let model, let photo {
            PhotoInfo(photo: photo, model: model)
        } else {
            Text("Fixture failed")
        }
    }

    private static func pendingState(_ asset: StoredAsset) -> AppleTrashOperation {
        AppleTrashOperation(
            assets: [asset],
            id: "33333333-3333-4333-8333-333333333333",
            outcome: .unknown,
            scope: "fixture",
            visibility: .absent
        )
    }

    private static func fixture(busy: Bool, multiple: Bool) throws -> LibraryModel {
        let asset = StoredAsset(
            appleVisibility: .visible,
            key: AssetKey(provider: .apple, scope: "fixture", assetID: "one"),
            name: "生成写真.JPG",
            revision: "1",
            resources: [
                PhotoResource(
                    id: "original",
                    name: "one.JPG",
                    role: .image,
                    sha1: String(repeating: "1", count: 40),
                    bytes: 12
                ),
            ],
            inventoryComplete: true
        )
        let root = FixtureCatalog.directory()
        let bridge = try CoreBridge(root: root)
        if VRTLaunch.arguments.contains("--pending") {
            let catalog = try FixtureCatalog(root: root, appleScope: "fixture")
            let operation = pendingState(asset)
            try catalog.insert(operation, id: operation.id, family: 13)
            try catalog.fence(asset.key, kind: 5, owner: "j13:" + operation.id)
        }
        var effects = try bridge.call(0, input: .object([
            "type": .string("initialize"), "scope": .string("fixture"),
        ])).decode([EffectRequest].self)
        guard effects.isEmpty else { throw CancellationError() }
        var assets = [asset]
        if multiple {
            var copy = asset
            copy.key.assetID = "two"
            copy.name = "生成写真のコピー.JPG"
            assets.append(copy)
        }
        effects = try bridge.call(0, input: .object([
            "type": .string("refresh"), "permission": .bool(false), "now": .number(1),
        ])).decode([EffectRequest].self)
        while let effect = effects.first {
            let value: JSONValue = effect.effect["Io"]?.type == "appleScanOpen" ?
                try .from(LibrarySnapshot(provider: .apple, scope: "fixture", assets: assets, access: .full)) : .null
            effects = try resolve(bridge, effect, value: value)
        }
        var view = try bridge.call(2).decode(ShellView.self)
        view.busy = busy
        return LibraryModel(bridge: bridge, snapshotView: view, images: [:])
    }

    private static func resolve(
        _ bridge: CoreBridge,
        _ effect: EffectRequest,
        value: JSONValue
    ) throws -> [EffectRequest] {
        try bridge.call(1, input: .object([
            "id": .number(Double(effect.id)), "response": .object(["value": value, "error": .null]),
        ])).decode([EffectRequest].self)
    }
}
