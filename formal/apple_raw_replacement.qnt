// Read-only Apple RAW+JPEG preflight. A diagnostic report describes one
// fresh comparison of visible source resources and an exact Immich stack.
// Reattachment is environmental: the preflight never writes to either library
// or creates a receipt. PhotoKit and Immich I/O are abstracted as read facts.
module apple_raw_replacement {
  type State = {
    available: Set[str],
    observation: Set[str],
    isFresh: bool,
    attempts: int,
    reattached: bool,
    firstReadMissingRAW: bool,
    everReported: bool,
    report: bool,
    reportedFacts: Set[str],
    reportedFresh: bool,
    writeRequests: Set[str]
  }
  var s: State

  val requiredFacts = Set(
    "Apple source visible", "Apple source resource pair complete",
    "Apple source album membership complete",
    "Immich exact two-member stack with stable IDs and roles",
    "Immich members visible and accessible", "JPEG hashes match", "RAW hashes match"
  )
  val sourceWithoutRAW = requiredFacts.exclude(Set("Apple source resource pair complete"))
  val writes = Set("Create", "Replace", "Delete", "PersistReceipt")

  action init = {
    nondet available = Set(requiredFacts, sourceWithoutRAW).oneOf()
    s' = {
      available: available, observation: Set(), isFresh: false, attempts: 0,
      reattached: false, firstReadMissingRAW: false, everReported: false,
      report: false, reportedFacts: Set(), reportedFresh: false,
      writeRequests: Set()
    }
  }

  // Model loss of each required fact independently. Removing either digest
  // fact includes original bytes changing after a successful comparison.
  action invalidateFacts = {
    nondet fact = s.available.oneOf()
    all {
      s.available == requiredFacts,
      s' = { ...s, available: s.available.exclude(Set(fact)), isFresh: false }
    }
  }

  // An initially incomplete iCloud pair may become readable after a pause
  // or a failed preflight. Its appearance does not refresh an earlier read.
  action reattach = all {
    s.available == sourceWithoutRAW,
    s' = { ...s, available: requiredFacts, isFresh: false, reattached: true }
  }

  action readEvidence = s' = { ...s, observation: s.available, isFresh: true }

  action diagnose(requireFresh: bool, requireComplete: bool): bool = {
    val report = (s.isFresh or not(requireFresh)) and
      (s.observation == requiredFacts or not(requireComplete))
    s' = { ...s, attempts: if (s.attempts < 2) s.attempts + 1 else s.attempts,
      firstReadMissingRAW: s.firstReadMissingRAW or
        (s.attempts == 0 and s.isFresh and s.observation == sourceWithoutRAW and not(report)),
      report: report, everReported: s.everReported or report, reportedFacts: s.observation, reportedFresh: s.isFresh,
      isFresh: false }
  }

  // Legacy entry points and repeat calls may occur after a successful
  // diagnosis. They provide no authorization and leave the libraries alone.
  action callLegacy = s' = { ...s, report: false, isFresh: false }
  action step = any {
    invalidateFacts, reattach, readEvidence, diagnose(true, true), callLegacy, s' = s
  }

  val noWrites = s.writeRequests == Set()
  val freshReport = s.report implies s.reportedFresh
  val completeReport = s.report implies s.reportedFacts == requiredFacts
  val safety = all { noWrites, freshReport, completeReport }

  action unsafeStaleEvidenceStep = any { step, diagnose(false, true) }
  action unsafeIncompleteEvidenceStep = any { step, diagnose(true, false) }
  action unsafeLegacyWriteStep = any {
    step, {
      nondet request = writes.oneOf()
      all {
        s.report, s.attempts == 2,
        s' = { ...s, writeRequests: s.writeRequests.union(Set(request)) }
      }
    }
  }

  // A failed first attempt followed by reattachment and new evidence can
  // reach a successful second diagnostic report.
  val neverDiagnosedAfterReattachment =
    not(s.report and s.firstReadMissingRAW and s.reattached and s.attempts == 2)

  val neverRejectedAfterBytesChange = not(all {
    s.attempts == 2, s.everReported, s.reportedFresh, not(s.report),
    not(s.reportedFacts.contains("RAW hashes match")),
    s.reportedFacts.union(Set("RAW hashes match")) == requiredFacts
  })
}
