public extension MediaKind {
    /// Other kinds follow the format; these follow from which files a photo has.
    static let basic: [Self] = [.photos, .videos, .live, .raw]

    var title: String {
        switch self {
        case .photos: "写真"
        case .videos: "ビデオ"
        case .live: "Live Photos"
        case .raw: "RAW"
        case .screenshots: "スクリーンショット"
        case .panoramas: "パノラマ"
        case .portraits: "ポートレート"
        case .hdr: "HDR"
        case .animated: "アニメーション"
        case .spatial: "空間"
        case .slowMotion: "スローモーション"
        case .timeLapse: "タイムラプス"
        case .screenRecordings: "画面収録"
        case .cinematic: "シネマティック"
        case .selfies: "セルフィー"
        case .bursts: "バースト"
        case .longExposure: "長時間露光"
        case .looping: "ループとバウンス"
        }
    }

    var symbol: String {
        switch self {
        case .photos: "photo"
        case .videos: "video.fill"
        case .live: "livephoto"
        case .raw: "camera.aperture"
        case .screenshots: "camera.viewfinder"
        case .panoramas: "pano"
        case .portraits: "person.crop.square"
        case .hdr: "sun.max"
        case .animated: "square.stack.3d.forward.dottedline"
        case .spatial: "cube"
        case .slowMotion: "slowmo"
        case .timeLapse: "timelapse"
        case .screenRecordings: "record.circle"
        case .cinematic: "film"
        case .selfies: "person.crop.circle"
        case .bursts: "square.stack.3d.down.right"
        case .longExposure: "camera.filters"
        case .looping: "repeat"
        }
    }
}

public extension SceneLabel {
    var title: String {
        switch self {
        case .documents: "書類"
        case .receipts: "レシート"
        case .qrCodes: "QR コード"
        case .handwriting: "手書き"
        case .illustrations: "イラスト"
        }
    }

    var symbol: String {
        switch self {
        case .documents: "doc.text"
        case .receipts: "receipt"
        case .qrCodes: "qrcode"
        case .handwriting: "pencil.and.scribble"
        case .illustrations: "paintpalette"
        }
    }
}
