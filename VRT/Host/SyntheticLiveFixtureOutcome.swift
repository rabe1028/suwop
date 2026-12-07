#if SUWOP_VRT
    import SwiftUI

    /// Reopen a completed synthetic confirmation without relaunching the fixture app.
    struct SyntheticLiveFixtureOutcome: View {
        let label: String
        let identifier: String
        let reset: (() -> Void)?

        var body: some View {
            if let reset {
                VStack {
                    outcome
                    Button("確認を開き直す", action: reset)
                        .accessibilityIdentifier("resetSyntheticLiveFixture")
                }
            } else {
                outcome
            }
        }

        private var outcome: some View {
            Text(label).accessibilityIdentifier(identifier)
        }
    }
#endif
