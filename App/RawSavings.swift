#if os(macOS)
    import AppKit
    import SuwopShell
    import SwiftUI

    struct RawSavingsMenu: View {
        @ObservedObject var model: LibraryModel
        let source: AssetKey

        let record: AssetReply?

        var body: some View {
            if source.provider == .apple, let asset = record?.asset, asset.key == source {
                let roles = asset.resources.map(\.role)
                if record?.rawSavings != nil || (roles.contains(.rawImage) && roles.contains(.image)) {
                    menu
                }
            }
        }

        private var menu: some View {
            let destinations = model.transferTargets.compactMap(\.connection).filter { $0.provider == .immich }
            return Menu("RAW を Immich に保管", systemImage: "externaldrive") {
                ForEach(destinations, id: \.self) { destination in
                    Button(model.connectionTitle(destination)) {
                        model.saveAppleRaw(source, destination: destination)
                    }
                }
            }
            .disabled(destinations.isEmpty)
            .accessibilityIdentifier("saveAppleRaw")
        }
    }

    extension LibraryModel {
        func saveAppleRaw(_ key: AssetKey, destination: GalleryDestinationKey) {
            do {
                try send([
                    "type": .string("saveAppleRaw"),
                    "keys": .from([key]),
                    "destination": .from(destination),
                    "id": .string(UUID().uuidString),
                    "intent": .string("move"),
                ]) { [weak self] success in
                    if success {
                        self?.deferredRefreshes.library = true
                    }
                }
            } catch { errorMessage = error.userFacingMessage }
        }
    }

    @MainActor func confirmRawSavings(_ data: JSONValue) throws -> JSONValue {
        let alert = NSAlert()
        switch data["action"].string {
        case "prepare":
            let name = try data["name"].decode(String.self)
            let destination = try data["destination"].decode(String.self)
            let bytes = try data["bytes"].decode(Int64.self)
            let size = ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
            alert.messageText = "Apple Photos に新しい JPEG を作成しますか？"
            alert.informativeText = """
            \(name)

            \(destination) で RAW（\(size)）と JPEG の原本一致を確認しました。
            Apple Photos に新しい JPEG を作成します。元の RAW＋JPEG の削除は、別の端末または iCloud.com で新しい JPEG を確認してから、別途承認できます。

            新しい JPEG は別の写真 ID になります。スマートアルバムへの所属、人物、カスタムメタデータ、追加日は引き継がれない場合があります。
            """
            alert.addButton(withTitle: "キャンセル")
            alert.addButton(withTitle: "新しい JPEG を作成")
            return .bool(alert.runModal() == .alertSecondButtonReturn)
        case "created":
            let jpegName = try data["jpegName"].decode(String.self)
            alert.messageText = "Apple Photos に新しい JPEG を作成しました"
            alert.informativeText = """
            \(jpegName)

            別の端末または iCloud.com の写真で、上のファイル名と一致する JPEG を開けることを確認してください。
            確認後、元の RAW＋JPEG を開き、その編集メニューから同じ Immich 接続を選んでください。元の RAW＋JPEG はまだ削除しないでください。
            """
            alert.addButton(withTitle: "閉じる")
            alert.runModal()
            return .bool(false)
        case "confirm":
            return try .bool(confirmRawSavingsDeletion(alert, data: data))
        case "archived":
            alert.messageText = "RAW保管済み"
            alert.addButton(withTitle: "閉じる")
            alert.runModal()
            return .bool(false)
        default:
            throw SuwopError("RAW 保管の確認内容を読み取れません。")
        }
    }

    @MainActor private func confirmRawSavingsDeletion(_ alert: NSAlert, data: JSONValue) throws -> Bool {
        let name = try data["name"].decode(String.self)
        let jpegName = try data["jpegName"].decode(String.self)
        guard !jpegName.isEmpty else { throw SuwopError("確認する JPEG のファイル名がありません。") }
        alert.alertStyle = .warning
        alert.messageText = "Apple Photos の元の RAW＋JPEG を削除しますか？"
        alert.informativeText = """
        削除する写真　\(name)
        確認する JPEG　\(jpegName)

        削除すると、元の写真は iCloud 写真を利用する端末からも削除されます。
        """
        let attestation = NSButton(
            checkboxWithTitle: "別の端末または iCloud.com で上のファイル名と一致する JPEG を確認しました",
            target: nil,
            action: nil
        )
        attestation.state = .off
        attestation.sizeToFit()
        alert.accessoryView = attestation
        alert.addButton(withTitle: "キャンセル")
        let delete = alert.addButton(withTitle: "元の RAW＋JPEG を削除")
        delete.hasDestructiveAction = true
        delete.keyEquivalent = ""
        return alert.runModal() == .alertSecondButtonReturn && attestation.state == .on
    }
#endif
