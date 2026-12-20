// Fixed raw result. Any ordering of the page is possible, e.g. all IDs
// have one fileCreatedAt. keys are ingestion times, independent of order.
module immich_pagination {
  val ids = Set(0, 1, 2, 3, 4)
  type Window = { lo: int, hi: int }
  type State = { keys: int -> int, pending: Set[Window], cap: int, published: Set[int],
    repeated: bool, phase: str, calls: int }
  var s: State
  action init = {
    nondet dates = ids.setOfMaps(Set(0, 1, 2)).oneOf()
    s' = { keys: dates, pending: Set({lo:0, hi:3}), cap: 2, published: Set(),
           repeated: false, phase: "read", calls: 0 }
  }

  def owned(w: Window): Set[int] =
    ids.filter(i => w.lo <= s.keys.get(i) and s.keys.get(i) < w.hi)
  def update(items: Set[int], todo: Set[Window], limit: int, phase: str): State =
    { ...s, published: s.published.union(items), pending: todo, cap: limit,
      repeated: s.repeated or s.published.intersect(items) != Set(),
      phase: phase, calls: s.calls + 1 }

  action step = {
    nondet w = s.pending.oneOf()
    // Immich includes equality on both sides. Sub-ms rows may be absent
    // from the left response. Only the right child ever publishes them.
    nondet extra = ids.filter(i => s.keys.get(i) == w.hi).powerset().oneOf()
    val raw = owned(w).union(extra)
    nondet page = raw.powerset().oneOf()
    val rest = s.pending.exclude(Set(w))
    val cuts = Set(1,2).filter(t => t < w.hi and page.exists(i => s.keys.get(i) == t)
      and page.exists(i => s.keys.get(i) < t))
    nondet cut = cuts.union(Set(0)).oneOf()
    all {
      s.phase == "read",
      // Depth-first traversal starts with the most recent window.
      s.pending.forall(j => j.lo <= w.lo),
      (if (raw.size() <= s.cap) page == raw else page.size() == s.cap),
      cut != 0 or cuts == Set(),
      s' = if (page == raw)
             update(page.filter(i => s.keys.get(i) < w.hi), rest, 2,
                    if (rest == Set()) "done" else "read")
           else if (cut != 0)
             update(Set(), rest.union(Set({lo:w.lo,hi:cut},{lo:cut,hi:w.hi})), 2, "read")
           else if (s.cap == 2) update(Set(), s.pending, 4, "read")
           else update(Set(), s.pending, 4, "blocked")
    }
  }

  // Old OFFSET can skip a different subset on a later request.
  action unsafeOffsetStep = {
    nondet skip = ids.powerset().oneOf()
    nondet page = ids.exclude(skip).powerset().oneOf()
    all {
      s.phase == "read", skip.size() == 2 * s.calls,
      page.size() == (if (s.calls == 2) 1 else 2),
      s' = update(page, s.pending, 2, if (s.calls == 2) "done" else "read")
    }
  }
  val complete = s.phase != "done" or s.published == ids
  val safety = all {
    complete, not(s.repeated),
    s.published == ids.filter(i => not(s.pending.exists(w => owned(w).contains(i)))),
    s.pending.forall(w => s.pending.forall(v => v == w or v.hi <= w.lo or w.hi <= v.lo)),
    s.calls <= 10,
  }
  val neverWidenedAndCompleted = s.phase != "done" or s.calls <= 5
}
