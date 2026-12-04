import SuwopShell

enum LibraryRuntimeRecovery {
    case idle
    case opening
    case unavailable
}

extension LibraryModel {
    func configurePrivateSessions(
        runtime: RustRuntime,
        shell: AppleShell,
        run: @escaping @MainActor ([String: JSONValue], ContentPresentationContext) async throws -> Void
    ) {
        shell.ordinaryContent.configure(runtime: runtime)
        shell.ordinaryLivePairEffects.configure(currentPresentations: {
            try await runtime.snapshot().view.ordinaryLivePairs
        })
        ordinaryLivePairImages.configure(
            runtime: runtime,
            access: shell.ordinaryLivePairImages,
            beginWorkflow: { shell.beginWorkflow() },
            run: run
        )
        ordinarySelected.configure(runtime: runtime, shell: shell, run: run)
        protection.configure(
            runtime: runtime,
            shell: shell,
            invalidateImages: { [weak self] in
                self?.invalidateThumbnails()
                self?.redactErrorAfterAccessChange()
            },
            publish: { [weak self] in self?.publish($0) }
        )
        immichLocked.configure(runtime: runtime, shell: shell) { [weak self] in self?.publish($0) }
        immichArchive.configure(runtime: runtime, shell: shell) { [weak self] in self?.publish($0) }
    }

    func resumeSessionCommands() {
        protection.resumeCommands()
        immichLocked.resumeCommands()
        immichArchive.resumeCommands()
        ordinarySelected.resumeCommands()
    }

    func retireSessionPresentations(at revision: UInt64) {
        shell?.invalidateContentPresentations()
        ordinarySelected.retireCommands()
        protection.discardRuntimePresentation(at: revision)
        immichLocked.discardRuntimePresentation(at: revision)
        immichArchive.revokeForConnectionChange(retiredAt: revision)
        invalidateThumbnails()
    }
}
