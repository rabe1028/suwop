import SuwopShell
import UIKit

/// Match AppleScanCursor isolation. Generating a page on MainActor stalls
/// unrelated gallery completions during the simulated native effect.
actor GalleryPerformanceScan {
    static let scope = "gallery-performance"
    static func token(_ count: Int) -> String {
        "generated-v1-\(count)"
    }

    let count: Int
    private var offset = 0

    init(count: Int) {
        self.count = count
    }

    func page(first: Bool, limit: Int) throws -> JSONValue {
        let end = min(count, offset + (first ? min(limit, 32) : limit))
        let assets = (offset ..< end).map { position in
            let index = count - 1 - position
            let id = String(index)
            let name = "\(index < 3 ? "q-match" : "generated")-\(id).jpg"
            return StoredAsset(
                appleVisibility: .visible,
                key: AssetKey(provider: .apple, scope: Self.scope, assetID: id),
                name: name,
                capturedAt: Date(timeIntervalSince1970: 1_600_000_000 + Double(index)),
                revision: "generated",
                resources: [PhotoResource(id: "original", name: name, role: .image)]
            )
        }
        offset = end
        if first {
            let page = LibrarySnapshot(provider: .apple, scope: Self.scope, assets: assets, access: .full)
            guard case var .object(fields) = try JSONValue.from(page) else { throw CancellationError() }
            if end < count {
                fields["scan"] = .string("generated")
                fields["token"] = .string(Self.token(count))
            }
            return .object(fields)
        }
        return try .object(["assets": .from(assets), "done": .bool(end == count)])
    }
}

@MainActor struct GalleryPerformanceRasters {
    let thumbnail = Self.make(size: CGSize(width: 80, height: 60), red: 233, green: 31, blue: 139)
    let preview = Self.make(size: CGSize(width: 480, height: 320), red: 18, green: 184, blue: 131)

    private static func make(size: CGSize, red: CGFloat, green: CGFloat, blue: CGFloat) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        format.preferredRange = .standard
        let fill = UIColor(red: red / 255, green: green / 255, blue: blue / 255, alpha: 1)
        return UIGraphicsImageRenderer(size: size, format: format).image { context in
            fill.setFill()
            context.fill(CGRect(origin: .zero, size: size))
        }
    }
}
