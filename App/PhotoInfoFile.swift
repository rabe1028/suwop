import Foundation
import SuwopShell
import SwiftUI

struct PhotoFileSummary: View {
    let asset: StoredAsset

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(asset.name)
            if let summary = asset.resources.formatSummary {
                Text(summary).font(.caption)
            }
        }
        .font(.subheadline)
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("photoInfoFile")
    }
}

extension [PhotoResource] {
    var formatSummary: String? {
        let formats = map(\.formatTitle).reduce(into: [String]()) { found, title in
            if !found.contains(title) {
                found.append(title)
            }
        }
        let bytes = compactMap(\.bytes).reduce(0, +)
        let size = bytes > 0 ? ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) : nil
        return formats.isEmpty ? nil : [formats.joined(separator: "＋"), size].compactMap(\.self).joined(separator: "・")
    }
}
