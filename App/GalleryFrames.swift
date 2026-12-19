#if os(macOS)
    import CoreFoundation
    import Foundation

    enum GalleryFrames {
        /// The previous frame names contained a process-specific address.
        /// AppKit restores the stable group ID independently. Start cleanup
        /// alongside launch and retry next launch if the process exits early.
        @discardableResult
        static func removeObsoleteFrames(in domain: String? = nil) -> Task<Void, Never> {
            Task.detached(priority: .userInitiated) {
                removeLegacyKeys(in: (domain as CFString?) ?? kCFPreferencesCurrentApplication)
            }
        }

        /// Remove just the obsolete keys in one batch. AppKit may be saving
        /// the current frame while we enumerate the previous names.
        /// Replacing the entire domain could overwrite unrelated settings.
        private static func removeLegacyKeys(in domain: CFString) {
            let user = kCFPreferencesCurrentUser
            let host = kCFPreferencesAnyHost
            guard let keys = CFPreferencesCopyKeyList(domain, user, host) as? [String] else { return }
            let prefix = "NSWindow Frame SwiftUI.WindowGroup<"
            guard keys.contains(where: { $0.hasPrefix(prefix) }) else { return }

            // Match the complete, generated ASCII name. Keep Foundation strings
            // in UTF-16 instead of walking every key as Swift Characters.
            let frame = #"\ANSWindow Frame SwiftUI\.WindowGroup<[a-zA-Z0-9_]+\.\(unknown context at \$[a-fA-F0-9]+\)"#
            let suffix = #"\.LibrarySceneRoot>-[0-9]+-AppWindow-[0-9]+\z"#
            guard let pattern = try? NSRegularExpression(pattern: frame + suffix) else { return }

            // Long frame names collide in the preferences dictionary. Reverse
            // enumeration reduced rehashing on macOS 27. Order is immaterial.
            let obsolete = keys.reversed().filter { key in
                let range = NSRange(location: 0, length: (key as NSString).length)
                return pattern.firstMatch(in: key, range: range) != nil
            }
            guard !obsolete.isEmpty else { return }
            CFPreferencesSetMultiple(nil, obsolete as CFArray, domain, user, host)
        }
    }
#endif
