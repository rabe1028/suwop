#if os(macOS)
    import AppKit
    import UniformTypeIdentifiers

    @MainActor struct MacHints {
        let model: LibraryModel

        func entry(isEnabled: Bool) -> MenuEntry {
            if model.automaticIndex.hintLibrary != nil {
                return .action("指紋の確認を停止して通常の照合に戻る") {
                    model.automaticIndex.setHints(nil, library: model)
                }
            }
            return .action("Immich原本で指紋の候補を探す…", isEnabled: isEnabled, chooseLibrary)
        }

        private func chooseLibrary() {
            let panel = NSOpenPanel()
            panel.title = "現在のシステム写真ライブラリを選択"
            panel.message = "このセッションではiCloudの自動取得を休止し、接続中のImmichから原本を順番に取得して確認します。通信量が大きくなる場合があります。候補は保存済みとして扱いません。"
            panel.prompt = "候補を探す"
            panel.allowedContentTypes = [UTType(filenameExtension: "photoslibrary") ?? .package]
            panel.treatsFilePackagesAsDirectories = false
            panel.begin { response in
                if response == .OK, let url = panel.url {
                    model.automaticIndex.setHints(url, library: model)
                }
            }
        }
    }
#endif
