#if os(iOS) || os(macOS)
    import enum CryptoKit.AES
    import struct CryptoKit.SymmetricKey
    import Foundation

    /// Only opaque PhotoKit cloud identifiers and manifest stamps cross devices.
    /// The random key travels separately and never enters the catalog.
    public enum IndexArchive {
        public static let limit = 64 * 1024 * 1024
        private static let header = Data("Suwop-Index-1".utf8)

        public static func seal(_ rows: [String: String]) throws -> (data: Data, code: String) {
            try validate(rows)
            let key = SymmetricKey(size: .bits128)
            let plain = try JSONEncoder().encode(rows)
            guard plain.count <= limit - 28,
                  let data = try AES.GCM.seal(plain, using: key, authenticating: header).combined
            else { throw SuwopError("索引が大きすぎます。") }
            return (data, key.withUnsafeBytes { Data($0).base64EncodedString() })
        }

        public static func open(_ data: Data, code: String) throws -> [String: String] {
            guard data.count <= limit, let key = Data(base64Encoded: code), key.count == 16
            else { throw SuwopError("ファイルまたは解除コードを確認してください。") }
            let plain = try AES.GCM.open(
                AES.GCM.SealedBox(combined: data),
                using: SymmetricKey(data: key),
                authenticating: header
            )
            let rows = try JSONDecoder().decode([String: String].self, from: plain)
            try validate(rows)
            return rows
        }

        private static func validate(_ rows: [String: String]) throws {
            guard !rows.isEmpty, rows.count <= 200_000,
                  rows.allSatisfy({ !$0.key.isEmpty && $0.key.utf8.count <= 4096 && $0.value.utf8.count == 64 })
            else { throw SuwopError("転送できる索引がありません。") }
        }
    }
#endif
