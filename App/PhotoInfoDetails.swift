import Foundation
import SuwopShell
import SwiftUI

struct PhotoDetailRow: Identifiable, Equatable {
    let id: String
    let title: String
    let value: String
}

/// What the libraries say about a photo. A copy that lacks a value yields to the next one.
struct PhotoDetailRows {
    private let detail: SuwopShell.PhotoInfo
    private let locale: Locale

    init(_ detail: SuwopShell.PhotoInfo, locale: Locale = .current) {
        self.detail = detail
        self.locale = locale
    }

    var rows: [PhotoDetailRow] {
        [
            row("kinds", "種類", kinds),
            row("size", "サイズ", size),
            row("camera", "カメラ", camera),
            row("lens", "レンズ", first(\.lens)),
            row("exposure", "撮影設定", exposure),
            row("people", "人物", people),
            row("added", "追加日", first(\.addedAt).map(added)),
        ].compactMap(\.self)
    }

    private func row(_ id: String, _ title: String, _ value: String?) -> PhotoDetailRow? {
        value.flatMap { $0.isEmpty ? nil : PhotoDetailRow(id: id, title: title, value: $0) }
    }

    private func first<Value>(_ field: KeyPath<AssetMetadata, Value?>) -> Value? {
        detail.copies.lazy.compactMap { $0.metadata?[keyPath: field] }.first
    }

    private func distinct(_ words: [String]) -> String {
        words.reduce(into: [String]()) { found, word in
            if !found.contains(word) {
                found.append(word)
            }
        }.joined(separator: "、")
    }

    private var kinds: String {
        let edited = detail.copies.contains { $0.metadata?.isEdited == true } ? ["編集済み"] : []
        return distinct(detail.copies.flatMap { $0.metadata?.kinds ?? [] }.compactMap(\.detailTitle) + edited)
    }

    private var size: String? {
        guard let width = detail.width ?? first(\.width), let height = detail.height ?? first(\.height),
              width > 0, height > 0 else { return nil }
        let pixels = "\(width) × \(height)"
        let millions = Double(width) * Double(height) / 1_000_000
        return millions < 0.1 ? pixels : "\(pixels)（\(number(millions, digits: 1)) MP）"
    }

    private var camera: String? {
        let make = first(\.cameraMake) ?? ""
        guard let model = first(\.cameraModel) else { return make }
        return make.isEmpty || model.localizedCaseInsensitiveContains(make) ? model : "\(make) \(model)"
    }

    private var exposure: String {
        [
            first(\.focalLength).map { "\(number($0, digits: 1)) mm" },
            first(\.aperture).map { "ƒ/\(number($0, digits: 1))" },
            first(\.exposureTime).flatMap(shutter),
            first(\.iso).map { "ISO \($0)" },
        ].compactMap(\.self).joined(separator: "・")
    }

    private func shutter(_ seconds: Double) -> String? {
        guard seconds.isFinite, seconds > 0 else { return nil }
        let fraction = (1 / seconds).rounded()
        return seconds < 0.3 && fraction < 1_000_000 ? "1/\(Int(fraction))秒" : "\(number(seconds, digits: 1))秒"
    }

    private var people: String {
        distinct(detail.copies.flatMap { $0.people ?? $0.metadata?.people ?? [] }.map(\.name).filter { !$0.isEmpty })
    }

    private func added(_ date: Date) -> String {
        date.formatted(Date.FormatStyle(date: .abbreviated, time: .shortened, locale: locale))
    }

    private func number(_ value: Double, digits: Int) -> String {
        value.formatted(.number.precision(.fractionLength(0 ... digits)).grouping(.never).locale(locale))
    }
}

extension SuwopShell.PhotoInfo {
    /// The captions of the copies and the texts of this app, each distinct one once.
    var shownDescription: String {
        let captions = copies.compactMap(\.metadata).compactMap { known in
            known.caption.map { known.captionTruncated == true ? "\($0)…" : $0 }
        }
        let notes = descriptions.compactMap(\.appDescription)
        return (captions + (notes.isEmpty ? [description] : notes))
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .reduce(into: [String]()) { found, text in
                if !text.isEmpty, !found.contains(text) {
                    found.append(text)
                }
            }.joined(separator: "\n")
    }
}

struct PhotoDetailSection: View {
    let detail: SuwopShell.PhotoInfo

    var body: some View {
        let rows = PhotoDetailRows(detail).rows
        if !rows.isEmpty {
            Section("詳細") {
                ForEach(rows) { row in
                    LabeledContent(row.title) { Text(row.value).textSelection(.enabled) }
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("photoInfoDetail-\(row.id)")
                }
            }
        }
    }
}

extension MediaKind {
    /// The storage section already names photos, videos, Live Photos and RAW.
    var detailTitle: String? {
        switch self {
        case .photos, .videos, .live, .raw: nil
        case .screenshots: "スクリーンショット"
        case .panoramas: "パノラマ"
        case .portraits: "ポートレート"
        case .hdr: "HDR"
        case .animated: "アニメーション"
        case .spatial: "空間写真・ビデオ"
        case .slowMotion: "スローモーション"
        case .timeLapse: "タイムラプス"
        case .screenRecordings: "画面収録"
        case .cinematic: "シネマティック"
        case .selfies: "セルフィー"
        case .bursts: "バースト"
        case .longExposure: "長時間露光"
        case .looping: "ループ・バウンス"
        }
    }
}
