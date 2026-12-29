# Suwop development

- Use Rust + Crux for core behavior: catalog identity, presence, transfer state,
  deletion eligibility, metadata policy, recovery and Immich API.
- Keep pure rules and shared types in `suwop-domain`, without I/O. Extend
  `CRATE_LAYERS` in `scripts/repo/check_architecture.py` when adding a crate.
- Keep catalog SQL and transactions in `suwop-repository`. Its analysis workers
  (`analysis_store`) write only analysis tables. Use scoped reads and bounded
  pages across the bridge. Keep PhotoKit fetch results inside an open scan.
- Development builds recreate older catalog epochs and refuse newer epochs.
  Use disposable roots for verification. Keep `apple-history` opt-in until
  the device evidence in #267 covers hide, unhide, deletion and limited access.
- Swift owns SwiftUI, presentation and thin Apple/native I/O adapters. It executes
  Rust effects; it must not reproduce domain decisions or assemble Immich routes.
- Generate Swift DTOs with `make generate-types`. Do not edit generated DTOs.
- Run `make check` before committing. Rust changes affecting the Apple boundary
  also require `make apple-build`; Immich contract changes require `make integration`.
- Use `make setup` for pinned tools (mise.toml / mise.lock) and repository hooks.
  Add or update tools only through mise; never download or brew-install them by hand. Preserve the
  user's global hooks. Do not suppress checks to commit or merge.
- Minimize dependencies to limit vulnerability exposure. Before adding one, prefer
  std/Apple frameworks or a short local implementation, then a small focused crate
  with few transitive dependencies; disable unused default features. Report the
  transitive crate count it adds (`cargo tree -e normal`).
- Rust unsafe code belongs only in the documented C ABI. Swift unchecked
  Sendable requires a narrow, documented native-API invariant.
- Moves require an explicit Move receipt and fresh source/destination
  verification. Legacy or Copy receipts never authorize deletion. Persist the
  deletion phase before native deletion; uncertain deletion is never retried.
- Report local checks, hosted CI and actual PhotoKit/device acceptance separately.
- SwiftUI changes also require `make vrt` using the environment in `VRT/environment.json`.
  Review visual differences before explicit `make vrt-record`; CI must never update baselines.

- For long checks and CI follow-up, use `.agents/skills/suwop-validation/SKILL.md`.
  `scripts/lib/verify.py` keeps complete logs and returns compact, source-bound results.

- Run Python through `uv run --no-project python`; manage Python environments
  and packages with `uv venv` / `uv pip`, including scripts and CI.
