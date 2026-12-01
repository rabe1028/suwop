import SwiftUI

struct PhotoOperationStatusContent: View {
    let progress: LibraryProgress
    let fallback: String
    let stop: () -> Void
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    var body: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 8) {
                    ScrollView {
                        progressText
                    }
                    .defaultScrollAnchor(.top)
                    HStack {
                        progressIndicator
                        Spacer()
                        stopOperation
                    }
                }
            } else {
                HStack(alignment: .center, spacing: 12) {
                    progressIndicator
                    progressText
                    stopOperation
                }
            }
        }
        .padding(12)
        .frame(maxWidth: 440)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
    }

    private var progressText: some View {
        LibraryProgressText(progress: progress, fallback: fallback)
            .font(.callout)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityIdentifier("photoOperationStatus")
    }

    private var progressIndicator: some View {
        ProgressView().controlSize(.small)
            .frame(width: 20, height: 20)
            .accessibilityHidden(true)
    }

    private var stopOperation: some View {
        Button("停止", action: stop)
            .fixedSize()
            .accessibilityIdentifier("stopPhotoOperation")
    }
}
