#if os(macOS)
    import Foundation
    import SuwopShell

    /// One local, digest-bound handoff for the entire process. No automatic
    /// retry after interruption: the next selection must consult the receipts.
    @MainActor enum OriginalCopyLaunch {
        private static var consumed = false

        static func run(_ model: LibraryModel) async {
            let prefix = "--suwop-copy-originals="
            let flags = CommandLine.arguments.filter { $0.hasPrefix(prefix) }
            guard !consumed, flags.count == 1, let flag = flags.first else { return }
            consumed = true
            do {
                let items = try claim(String(flag.dropFirst(prefix.count)))
                for item in items {
                    while !model.canStartWork || model.isBusy {
                        try await Task.sleep(for: .seconds(1))
                    }
                    try Task.checkCancellation()
                    guard model.errorMessage == nil else { return }
                    guard CloudIndexBudget.available(), !ProcessInfo.processInfo.isLowPowerModeEnabled,
                          [.nominal, .fair].contains(ProcessInfo.processInfo.thermalState)
                    else {
                        throw SuwopError("空き容量、電源、温度を確認してください。指定されたコピーを停止しました。")
                    }
                    let success: Bool = await withCheckedContinuation { continuation in
                        let event: [String: JSONValue] = if let id = item["verifyReceipt"].string {
                            [
                                "type": .string("verifyOriginals"), "keys": item["keys"],
                                "id": .string(id), "workspace": .string(UUID().uuidString),
                            ]
                        } else {
                            [
                                "type": .string("copyOriginals"),
                                "keys": item["keys"], "destination": item["destination"],
                                "revision": item["revision"], "originals": item["originals"],
                                "id": .string(UUID().uuidString), "now": .number(Date().timeIntervalSince1970),
                            ]
                        }
                        model.send(event) { continuation.resume(returning: $0) }
                    }
                    guard success else { return }
                    model.copiesNeedRefresh = true
                    try await Task.sleep(for: .seconds(1))
                }
                if model.canStartWork, !model.isBusy {
                    model.copiesNeedRefresh = false
                    model.refresh(preservingError: true)
                }
            } catch is CancellationError {
                return
            } catch {
                model.errorMessage = error.userFacingMessage
            }
        }

        private static func claim(_ digest: String) throws -> [JSONValue] {
            let invalid = SuwopError("コピーの対象を確認できません。もう一度、一覧を確認してください。")
            guard digest.utf8.count == 64, digest.allSatisfy({ $0.isASCII && $0.isHexDigit }) else { throw invalid }
            let url = URL.applicationSupportDirectory.appending(path: "Suwop/copy-\(digest).json")
            let info = try url.resourceValues(forKeys: [
                .isRegularFileKey,
                .isSymbolicLinkKey,
                .fileSizeKey,
                .creationDateKey,
            ])
            guard info.isRegularFile == true, info.isSymbolicLink != true,
                  let size = info.fileSize, size <= 1_048_576,
                  let created = info.creationDate, (0 ... 300).contains(Date().timeIntervalSince(created))
            else { throw invalid }
            let data = try Data(contentsOf: url)
            guard data.count == size, let text = String(data: data, encoding: .ascii),
                  try CoreBridge.utility(31, input: .string(text)).string == digest,
                  case let .array(items) = try JSONDecoder().decode(JSONValue.self, from: data),
                  (1 ... 100).contains(items.count) else { throw invalid }
            try FileManager.default.removeItem(at: url)
            return items
        }
    }
#endif
