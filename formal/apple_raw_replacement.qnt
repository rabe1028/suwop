// One Apple RAW+JPEG replacement. Readback facts compare against the durable
// operation record. Any one fact may fail per execution, including after approval.
// Immich is read-only. The model represents operator attestation as input;
// it cannot check iCloud sync or whether the operator saw the stated filename.
// Native bytes, provider behavior and races after final readback are outside
// the model.
module apple_raw_replacement {
  type State = {
    intent: str,
    phase: str,
    permit: str,
    pending: str,
    createdId: int,
    candidateId: int,
    attestedFilename: str,
    attestationLocation: str,
    readback: Set[str],
    approved: bool,
    sourcePresent: bool,
    createRequests: int,
    deleteRequests: int,
    createWasRecorded: bool,
    deleteWasRecorded: bool,
    deletionReadback: Set[str]
  }
  var s: State
  val noId = -1
  val sourceId = 0
  val newId = 1
  val sourceFilename = "source.jpg"
  val replacementFilename = "unique-replacement.jpg"
  val unrelatedFilename = "unrelated.jpg"

  val requiredReadback = Set(
    "Apple source JPEG SHA-256", "Apple source RAW SHA-256",
    "Apple replacement is JPEG-only", "Apple replacement JPEG SHA-256",
    "Apple replacement metadata", "Apple replacement albums",
    "Immich JPEG visible and accessible", "Immich RAW visible and accessible",
    "Immich JPEG SHA-256", "Immich RAW SHA-256",
    "Immich exact two-member stack", "Immich stable member IDs and roles"
  )

  action init = {
    nondet intent = Set("Move", "Copy", "Legacy").oneOf()
    s' = {
      intent: intent, phase: "Idle", permit: "None", pending: "None",
      createdId: noId, candidateId: noId, attestedFilename: "", attestationLocation: "None",
      readback: requiredReadback, approved: false, sourcePresent: true,
      createRequests: 0, deleteRequests: 0,
      createWasRecorded: true, deleteWasRecorded: true, deletionReadback: Set()
    }
  }

  // Saving the pre-mutation record grants a volatile, single-use permit.
  action persistCreation = all {
    s.phase == "Idle", s.intent == "Move",
    s' = { ...s, phase: "Creating", permit: "Create" }
  }

  action submitCreation(allowRetry: bool): bool = all {
    s.pending == "None",
    (s.phase == "Creating" and s.permit == "Create") or
      (allowRetry and s.phase == "CreationUncertain" and s.createRequests == 1),
    s' = { ...s, permit: "None", pending: "Create",
      createRequests: s.createRequests + 1,
      createWasRecorded: s.createWasRecorded and s.phase == "Creating" }
  }

  // Applied effects can outlive the process. The durable record gets a
  // candidate ID only when the creation result is known and saved.
  action finishCreation = {
    nondet id = Set(noId, sourceId, newId).oneOf()
    nondet recorded = Set(false, true).oneOf()
    val known = s.phase == "Creating" and recorded and id != noId
    all {
      s.pending == "Create",
      s' = { ...s, pending: "None", createdId: id,
        candidateId: if (known) id else noId,
        phase: if (known) "Created" else "CreationUncertain" }
    }
  }

  val knownReplacement = s.candidateId != noId and s.candidateId != sourceId and
    s.candidateId == s.createdId
  // The distinct candidate ID and unique filename refer to the same JPEG.
  val cloudConfirmed = s.candidateId == newId and
    s.attestedFilename == replacementFilename and
    Set("OtherDevice", "iCloud.com").contains(s.attestationLocation)

  action attestICloud = {
    nondet location = Set("SameDevice", "OtherDevice", "iCloud.com").oneOf()
    nondet filename = Set(sourceFilename, replacementFilename, unrelatedFilename).oneOf()
    all {
      s.phase == "Created",
      s' = { ...s, attestedFilename: filename, attestationLocation: location }
    }
  }

  action invalidateReadback = {
    nondet missing = requiredReadback.oneOf()
    all {
      Set("Created", "Approved", "Deleting").contains(s.phase),
      s.readback == requiredReadback,
      s' = { ...s, readback: s.readback.exclude(Set(missing)) }
    }
  }

  action approveDeletion = all {
    s.phase == "Created", s.intent == "Move", s.sourcePresent,
    knownReplacement, cloudConfirmed, s.readback == requiredReadback,
    s' = { ...s, phase: "Approved", approved: true }
  }

  action persistDeletion = all {
    s.phase == "Approved",
    s' = { ...s, phase: "Deleting", permit: "Delete" }
  }

  // Treat the final source/destination readback and dispatch as one step.
  action submitDeletion(requireFreshReadback: bool, allowRetry: bool): bool = all {
    s.sourcePresent, s.pending == "None",
    (s.phase == "Deleting" and s.permit == "Delete") or
      (allowRetry and s.phase == "DeletionUncertain" and s.deleteRequests == 1),
    not(requireFreshReadback) or s.readback == requiredReadback,
    s' = { ...s, permit: "None", pending: "Delete",
      deleteRequests: s.deleteRequests + 1, deletionReadback: s.readback,
      deleteWasRecorded: s.deleteWasRecorded and s.phase == "Deleting" }
  }

  action finishDeletion = {
    nondet applied = Set(false, true).oneOf()
    nondet recorded = Set(false, true).oneOf()
    all {
      s.pending == "Delete",
      s' = { ...s, pending: "None", sourcePresent: s.sourcePresent and not(applied),
        phase: if (s.phase == "Deleting" and applied and recorded) "Replaced"
          else "DeletionUncertain" }
    }
  }

  // Crash and restart discard volatile authority. A pending native call may
  // still finish, but neither an unspent permit nor a lost result is retried.
  action crash = any {
    all {
      s.phase == "Creating",
      s' = { ...s, phase: "CreationUncertain", permit: "None" }
    },
    all {
      s.phase == "Deleting",
      s' = { ...s, phase: "DeletionUncertain", permit: "None" }
    },
    // Recovered approval must be obtained again before recording deletion.
    all {
      s.phase == "Approved",
      s' = { ...s, phase: "Created", approved: false }
    }
  }

  action step = any {
    persistCreation, submitCreation(false), finishCreation, attestICloud,
    invalidateReadback, approveDeletion, persistDeletion, submitDeletion(true, false),
    finishDeletion, crash, s' = s
  }

  val durableBeforeMutations = s.createWasRecorded and s.deleteWasRecorded
  val noCreationRetry = s.createRequests <= 1
  val noDeletionRetry = s.deleteRequests <= 1
  val freshReadbackBeforeDeletion =
    s.deleteRequests == 0 or s.deletionReadback == requiredReadback
  val explicitMoveBeforeMutation = s.createRequests == 0 or s.intent == "Move"
  val verifiedAndApprovedBeforeDeletion = s.deleteRequests == 0 or all {
    s.intent == "Move", s.approved, knownReplacement, cloudConfirmed
  }
  val deletionMatchesOutcome = all {
    not(s.sourcePresent) implies s.deleteRequests > 0,
    (s.phase == "Replaced") implies not(s.sourcePresent)
  }
  val safety = all {
    durableBeforeMutations, noCreationRetry, noDeletionRetry,
    freshReadbackBeforeDeletion, explicitMoveBeforeMutation,
    verifiedAndApprovedBeforeDeletion, deletionMatchesOutcome
  }

  action unsafeStaleReadbackStep = any { step, submitDeletion(false, false) }
  action unsafeRetryStep = any { step, submitCreation(true), submitDeletion(true, true) }

  // The safe step must reach a recorded replacement with the old pair removed.
  val neverReplaced = s.phase != "Replaced"
}
