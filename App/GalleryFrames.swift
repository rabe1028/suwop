#if os(macOS)
    import CoreFoundation
    import Foundation

    enum GalleryFrames {
        /// The previous frame names contained a process-specific address.
        /// Remove just those keys in one batch before AppKit restores windows.
        /// Replacing the entire domain could overwrite unrelated settings.
        static func removeObsoleteFrames(in domain: CFString = kCFPreferencesCurrentApplication) {
            let user = kCFPreferencesCurrentUser
            let host = kCFPreferencesAnyHost
            guard let keys = CFPreferencesCopyKeyList(domain, user, host) as? [String] else { return }
            let prefix = "NSWindow Frame SwiftUI.WindowGroup<"
            let oldFrame = /\w+\.\(unknown context at \$[a-fA-F0-9]+\)\.LibrarySceneRoot>-\d+-AppWindow-\d+/
            let obsolete = keys.filter {
                $0.hasPrefix(prefix) && $0.dropFirst(prefix.count).wholeMatch(of: oldFrame) != nil
            }
            guard !obsolete.isEmpty else { return }
            CFPreferencesSetMultiple(nil, obsolete as CFArray, domain, user, host)
        }
    }
#endif
