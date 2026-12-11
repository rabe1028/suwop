import Foundation
import SuwopShell
import Testing

@Test func foreignErrorMessageKeepsOnlyDomainAndCode() {
    let error = NSError(domain: "PHPhotosErrorDomain", code: 3300, userInfo: [
        NSLocalizedDescriptionKey: "IMG_0001.HEIC could not be deleted",
        NSFilePathErrorKey: "/private/var/IMG_0001.HEIC",
    ])

    #expect(error.userFacingMessage == "処理を完了できませんでした（PHPhotosErrorDomain 3300）。")
}

@Test func unknownDomainIsDroppedBecauseItMayCarryAPath() {
    let error = NSError(domain: "provider:/private/IMG_0001.HEIC", code: 1)

    #expect(error.userFacingMessage == "処理を完了できませんでした（コード 1）。")
}

@Test func knownFoundationFailuresKeepTheirCause() {
    let offline = URLError(.notConnectedToInternet)
    let full = NSError(domain: NSCocoaErrorDomain, code: NSFileWriteOutOfSpaceError, userInfo: [
        NSFilePathErrorKey: "/private/var/IMG_0001.HEIC",
    ])

    #expect(offline.userFacingMessage == "ネットワークに接続できません。接続を確認してから再試行してください。")
    #expect(full.userFacingMessage == "端末の空き容量が不足しています。")
}

@Test func appMessagesPassThroughUnchanged() {
    #expect(SuwopError("保存先を確認してください。").userFacingMessage == "保存先を確認してください。")
    #expect(PreviewLoadError.http(404).userFacingMessage == PreviewLoadError.http(404).errorDescription)
}
