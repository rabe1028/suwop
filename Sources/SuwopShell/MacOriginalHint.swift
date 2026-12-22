#if os(macOS)
    import Foundation
    import SQLite3

    /// The selector belongs to the class object. Use dynamic dispatch so a
    /// missing private framework or changed selector disables this adapter.
    @objc private protocol AppleFileIdentity {
        @objc(fingerPrintForFileAtURL:error:) func suwopFileIdentity(_ url: NSURL) throws -> NSString
    }

    public enum MacOriginalHint {
        public static func fingerprint(_ url: URL) throws -> String {
            let bundle = Bundle(path: "/System/Library/PrivateFrameworks/CloudPhotoLibrary.framework")
            guard let type = bundle?.classNamed("CPLResourceIdentity") else { throw unavailable }
            let target = type as AnyObject
            guard target.responds(to: #selector(AppleFileIdentity.suwopFileIdentity(_:))),
                  let value = try target.suwopFileIdentity(url as NSURL) as String?
            else { throw unavailable }
            return value
        }

        private static var unavailable: SuwopError {
            SuwopError("このMacでは写真の指紋を読み取れません。")
        }

        private static func resourceKind(_ type: Int) -> (Int32, Int32)? {
            switch type {
            case 1: (0, 1)
            case 2: (1, 1)
            case 4: (4, 17)
            case 9: (3, 18)
            default: nil
            }
        }

        /// Keep the UUID lookup in the outer loop. SQLite can otherwise walk every
        /// resource of a given type before checking the asset, twice per file.
        static let resourceQuery = """
        SELECT r.ZFINGERPRINT, r.ZDATALENGTH FROM ZASSET a
        CROSS JOIN ZINTERNALRESOURCE r ON r.ZASSET=a.Z_PK
        WHERE a.ZUUID=? AND r.ZVERSION=0 AND r.ZDATASTORECLASSID=0
        AND r.ZRESOURCETYPE=? AND r.ZDATASTORESUBTYPE=? LIMIT 2
        """

        /// Exact resource only. A primary stable hash cannot stand in for
        /// the alternate original or the motion component of a Live Photo.
        public static func lookup(library: URL, assetID: String, resource: String, bytes: Int64) throws -> String? {
            guard let prefix = assetID.split(separator: "/").first, let uuid = UUID(uuidString: String(prefix)),
                  let suffix = resource.split(separator: ":").last, let type = Int(suffix), bytes > 0
            else { return nil }
            guard let kind = resourceKind(type) else { return nil }
            let opened = library.startAccessingSecurityScopedResource()
            defer {
                if opened {
                    library.stopAccessingSecurityScopedResource()
                }
            }
            let path = library.appendingPathComponent("database/Photos.sqlite").path
            var handle: OpaquePointer?
            let result = sqlite3_open_v2(path, &handle, SQLITE_OPEN_READONLY, nil)
            defer { sqlite3_close(handle) }
            guard result == SQLITE_OK else { throw unavailable }
            var statement: OpaquePointer?
            defer { sqlite3_finalize(statement) }
            guard sqlite3_prepare_v2(handle, resourceQuery, -1, &statement, nil) == SQLITE_OK else { throw unavailable }
            return try uuid.uuidString.withCString { identifier in
                defer { sqlite3_clear_bindings(statement) }
                guard sqlite3_bind_text(statement, 1, identifier, -1, nil) == SQLITE_OK,
                      sqlite3_bind_int(statement, 2, kind.0) == SQLITE_OK,
                      sqlite3_bind_int(statement, 3, kind.1) == SQLITE_OK,
                      sqlite3_step(statement) == SQLITE_ROW
                else { throw unavailable }
                guard sqlite3_column_int64(statement, 1) == bytes,
                      sqlite3_column_bytes(statement, 0) == 28,
                      let raw = sqlite3_column_text(statement, 0)
                else { return nil }
                let value = String(cString: raw)
                guard sqlite3_step(statement) == SQLITE_DONE else { throw unavailable }
                return value
            }
        }
    }
#endif
