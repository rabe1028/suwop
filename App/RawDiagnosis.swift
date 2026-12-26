#if os(macOS)
    import AppKit
    import SuwopShell
    import SwiftUI

    struct RawDiagnosisMenu: View {
        @ObservedObject var model: LibraryModel
        let source: AssetKey
        let record: AssetReply?

        var body: some View {
            if source.provider == .apple, let asset = record?.asset, asset.key == source {
                let roles = asset.resources.map(\.role)
                if roles.contains(.rawImage), roles.contains(.image) {
                    menu
                }
            }
        }

        private var menu: some View {
            let targets = model.transferTargets.compactMap(\.connection).filter { $0.provider == .immich }
            return Menu("RAW＋JPEG の保管状況を診断", systemImage: "checkmark.magnifyingglass") {
                ForEach(targets, id: \.self) { destination in
                    Button(model.connectionTitle(destination)) {
                        diagnose(destination)
                    }
                }
            }
            .disabled(targets.isEmpty || model.isBusy)
            .accessibilityIdentifier("diagnoseAppleRaw")
        }

        private func diagnose(_ target: GalleryDestinationKey) {
            do {
                try model.send([
                    "type": .string("diagnoseAppleRaw"),
                    "keys": .from([source]),
                    "destination": .from(target),
                    "id": .string(UUID().uuidString),
                ])
            } catch { model.errorMessage = error.userFacingMessage }
        }
    }

    @MainActor func showRawDiagnosis(_ data: JSONValue) throws {
        let name = try data["name"].decode(String.self)
        let destination = try data["destination"].decode(String.self)
        let albums = try data["albums"].decode(Int.self)
        let raw = try ByteCountFormatter.string(fromByteCount: data["rawBytes"].decode(Int64.self), countStyle: .file)
        let jpeg = try ByteCountFormatter.string(fromByteCount: data["jpegBytes"].decode(Int64.self), countStyle: .file)
        let alert = NSAlert()
        alert.messageText = "RAW と JPEG の両原本が一致しました"
        alert.informativeText = """
        \(name)
        RAW　\(raw)　　JPEG　\(jpeg)
        Apple Photos の通常アルバム　\(albums)件

        \(destination) の同じスタックに、この2つの原本が入っています。

        iCloud 写真では JPEG を登録し直すと RAW が再び付くことがあります。容量の削減は行いません。写真は変更していません。
        """
        alert.addButton(withTitle: "閉じる")
        alert.runModal()
    }
#endif
