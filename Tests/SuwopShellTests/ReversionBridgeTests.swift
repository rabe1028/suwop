import Foundation
import SuwopShell
import Testing

private func reversionConfirmation(_ abi: EditingABI) throws -> (EffectRequest, StoredAsset) {
    var asset = editingAsset()
    asset.revision = "edited"
    asset.resources.append(PhotoResource(id: "adjustment", name: "foreign-edit.bin", role: .auxiliary))
    try abi.initialize(asset)
    let inspect = try abi.event("revertImage", data: [
        "key": .from(asset.key), "id": .string("11111111-1111-4111-8111-111111111111"),
    ])
    #expect(inspect.effect["Io"]?.type == "appleReversionInspect")
    let confirmation = try abi.next(
        inspect,
        value: .from(AppleReversionFacts(asset: asset, canEdit: true, hasAdjustments: true)),
        type: "confirmReversion"
    )
    let prompt = try #require(confirmation.effect["Io"]?.data?["prompt"]).decode(ReversionPrompt.self)
    #expect(prompt.key == asset.key && prompt.name == asset.name)
    return (confirmation, asset)
}

@Test func cancellingReversionAcrossABIStopsBeforeDownloadingOrWriting() throws {
    let abi = try EditingABI()
    let (confirmation, asset) = try reversionConfirmation(abi)
    #expect(try abi.resolve(confirmation, value: .bool(false)).isEmpty)
    let view = try abi.bridge.call(2).decode(ShellView.self)
    #expect(!view.busy && view.error == nil)
    #expect(try abi.bridge.query.singleDetail().members.first?.revision == asset.revision)
    #expect(try abi.bridge.query.singleDetail().operationKeys == [asset.key])
    #expect(try !abi.bridge.query.hasReceipts())
}

@Test func verifiedReversionReadsBackImmutableOriginalsAndKeepsMetadataAcrossABI() throws {
    let abi = try EditingABI()
    let (confirmation, asset) = try reversionConfirmation(abi)
    let workspace = try abi.next(confirmation, value: .bool(true), type: "workspace")
    let before = try abi.next(workspace, value: .string("/tmp/reversion-abi"), type: "appleExport")
    let sourceFolder = try #require(before.effect["Io"]?.data?["directory"].string)
    let revert = try abi.next(
        before, value: .from(editingBundle(asset, directory: sourceFolder)), type: "appleRevert"
    )
    let expected = try #require(revert.effect["Io"]?.data?["asset"]).decode(StoredAsset.self)
    #expect(expected.key == asset.key && expected.revision == "edited")
    var saved = asset
    saved.revision = "original again"
    saved.modifiedAt = Date(timeIntervalSince1970: 30)
    saved.resources.removeAll { !$0.role.isOriginal }
    let resultFolder = try #require(revert.effect["Io"]?.data?["directory"].string)
    let result = try AppleReversionResult(
        facts: AppleReversionFacts(asset: saved, canEdit: true, hasAdjustments: false),
        originals: editingBundle(saved, directory: resultFolder)
    )
    let cleanup = try abi.next(revert, value: .from(result), type: "cleanup")
    let recorded = try #require(try abi.bridge.query.ordinaryAsset(asset.key))
    #expect(recorded.key == asset.key && recorded.revision == "original again")
    #expect(recorded.capturedAt == asset.capturedAt && recorded.isFavorite == asset.isFavorite)
    #expect(recorded.latitude == asset.latitude && recorded.longitude == asset.longitude)
    #expect(cleanup.effect["Io"]?.data?["path"].string == "/tmp/reversion-abi")
    #expect(try abi.resolve(cleanup, value: .null).isEmpty)
    let view = try abi.bridge.call(2).decode(ShellView.self)
    #expect(try !view.busy && view.error == nil && !abi.bridge.query.hasReceipts())
    #expect(try abi.bridge.query.singleDetail().previewChoices.first(where: \.selected)?.key == asset.key)
}
