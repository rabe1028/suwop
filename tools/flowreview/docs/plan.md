# flowreview delivery plan

This plan builds flowreview as described in [design.md](design.md). Each pull request is one change with its own evidence. Check a box only when you can point at the evidence.

## Landing order and dependencies

| PR | Branch | Depends on | May touch |
| --- | --- | --- | --- |
| 1. Spec and plan | `claude/flowreview-spec` | main | `tools/flowreview/**`, `VRT/Flows/**`, `Makefile` |
| 2. ACP captions | `codex/flowreview-acp` | The scaffold commit of PR 1 | `tools/flowreview/src/{acp,caption,sha256}.rs`, `tools/flowreview/tests/acp*`, `tools/flowreview/Cargo.toml` |
| 3. Runner and trace capture | `claude/flowreview-runner` | PR 1 | `tools/flowreview/runner/**`, `tools/flowreview/src/{classify,trace}.rs`, `scripts/vrt/**`, `Makefile` |
| 4. Review page | `claude/flowreview-review` | PR 1, and PR 2 for captions | `tools/flowreview/src/{graph,diff,layout,render}.rs`, `tools/flowreview/viewer/**` |
| 5. CI and pilot removal | `claude/flowreview-ci` | PR 3, PR 4 | `.github/workflows/**`, `experiments/video-flow/**`, `tools/flowreview/{src,tests,docs}/**`, `scripts/vrt/**`, `scripts/README.md`, `Makefile` |
| 6. Profiles side by side | `claude/flowreview-profiles` | PR 5 | `tools/flowreview/**`, `VRT/Flows/profiles.yaml`, `Makefile`, `.github/workflows/flow-review.yml` |

PR 2 and PR 1 run in parallel. PR 3 and PR 4 run in parallel after PR 1, because PR 1 defines the trace types.

## PR 1. Spec and plan

- [x] Depends on: main.
- [x] Builds: the typed model and its YAML parser, `flowreview check`, `flowreview plan`, and the trace types from the design's data shapes.
- [x] Builds: suwop flow files in `VRT/Flows/` for the video lock flow, split into `library` and `immich-pin`, with the back transitions that the pilot could not express.
- [x] Builds: `make flowreview-check`, which runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` for `tools/flowreview`, and runs as part of `make check`.
- [x] Result: `flowreview check VRT/Flows` exits 0. A file with a misspelled key or a dangling `to` exits 1 with the file, the line, and the column. Evidence: `make flowreview-lint`, and `check_reports_a_misspelled_key_with_file_line_and_column` and `check_reports_a_dangling_to_with_file_line_and_column` in `tests/flowreview/cli.rs`.
- [x] Verification, unit: parser tests for every action form, for `9:41`, `no`, and `135790` as strings, and for each validation error. Plan tests assert that every transition appears in exactly one path end and that no path is a prefix of another. Evidence: `reads_every_action_form`, `keeps_plain_scalars_as_strings`, and one `rejects_*` test per error in `tests/flowreview/spec.rs`, and `covers_every_transition_with_paths_that_are_not_prefixes` in `tests/flowreview/plan.rs`.
- [x] Verification, live: `flowreview plan VRT/Flows --context immich-pin --profile iphone-ax3-ja` prints a plan that covers every `immich-pin` transition. Evidence: its 2 paths walk Sign in, Cancel sign-in, Cancel lock change, and Close lock sheet.

## PR 2. ACP captions

- [x] Depends on: the scaffold commit of PR 1.
- [x] Builds: the SHA-256 module, the ACP client, the caption prompt and answer parser, the caption cache, and `flowreview caption-pair --base <png> --head <png> --context <text> --agent <command>`.
- [x] Result: the command prints a caption JSON for a pair of screenshots. Evidence: the live check below.
- [x] Verification, unit: SHA-256 against the NIST vectors. The ACP client against a fake agent process that answers `initialize`, `session/new`, and `session/prompt`, asks for one permission, and streams the answer in two chunks. The parser accepts a fenced JSON answer and rejects a missing `summary`. Evidence: `nist_vectors` in `src/sha256.rs`, `negotiates_rejects_permission_and_streams_text` in `tests/acp.rs`, and `parses_object_and_single_fence` and `rejects_invalid_summary_and_impact` in `tests/acp_caption.rs`.
- [x] Verification, live: with `npx -y @agentclientprotocol/claude-agent-acp`, a pair with a changed title gets a caption that names the title. An identical pair gets `impact: none`. Evidence: the PR 2 commit, against version 0.116.0. The changed pair's caption named the wrapped title and the larger text, and the identical pair returned `impact: none`.

## PR 3. Runner and trace capture

- [x] Depends on: PR 1.
- [x] Builds: `runner/FlowReviewRunner.swift` and the classifier. The suwop capture script that builds one revision, installs head's UI tests, runs the plan, and writes the trace is written here, but the last commit holds it back because it locks only the checkout it runs from. PR 5 adds it back with a lock on the target checkout.
- [x] Result: a trace directory with one arrival per planned step. Evidence: the PR 3 runner commit. The runner writes a record for every planned step, with `timed_out`, `action_failed`, and `not_run` arrivals when the app misbehaves.
- [x] Verification, unit: classifier tests for known, unknown, and ambiguous arrivals. Evidence: `tests/flowreview/classify.rs`. Per the PR 3 commit, three injected bugs each failed them.
- [ ] Verification, live: on the iOS Simulator from `VRT/environment.json`, every `immich-pin` and `library` path arrives. A deliberately wrong `identify` makes the step fail as the wrong state. The PR 3 commits record the AX3 identify fixes but neither result. In PR 5, one capture of every context reached all 15 arrivals. No commit records the wrong `identify` result.

## PR 4. Review page

- [x] Depends on: PR 1. Captions need PR 2.
- [x] Builds: the graph and status computation, the tree diff, the layout, the HTML page, and `flowreview review`.
- [x] Result: one HTML file with the context map, each context graph with back edges, and the detail panel. Evidence: the PR 4 commit.
- [x] Verification, unit: tree-diff tests for a changed label and for identical trees. Layout tests for a back edge and a branch. Evidence: `tree_fields_and_anonymous_siblings` and `layout_uses_entry_distances_neighbor_order_and_back_arcs` in `tests/flowreview/review.rs`.
- [x] Verification, live: a review of a base and a head that differ in one label marks that state as changed and lists the label change. A review of two identical traces marks everything as same. Screenshots of the page at desktop and portrait widths. Evidence: a head that renamed the PIN sign-in section header, captured on `iphone-ax3-ja` against main at dcdad1c, reviewed `immich-pin/credentials` and `Verify with PIN` as changed, with the header's removed and added text in the tree changes and a caption that names both texts, and the other 5 states and 7 transitions as same. The page showed the context map, the context graph, and the detail panel at 1440 and 390 pixels wide. Two identical captures are the PR 5 evidence below.

## PR 5. CI and pilot removal

- [x] Depends on: PR 3 and PR 4.
- [x] Builds: `flowreview plan` without `--context`, which plans every context in one plan, so one capture and one review cover the whole app. `make flowreview-capture` captures every context when `CONTEXT` is empty.
- [x] Builds: CI runs the tool's checks. `make lint-common` (Rust lint) runs `flowreview-lint`: fmt, clippy, and `flowreview check VRT/Flows`. `make test` (Rust debug) runs `flowreview-test`.
- [x] Builds: a workflow that captures base and head with flowreview, uploads the review with both traces, and fails when an arrival of head fails `flowreview verify`. The review reads base's flows when they pass `flowreview check`. Deletes `experiments/video-flow` and `.github/workflows/video-flow-review.yml`.
- [x] Builds, after the cross-model review: `verify` applies the review's check, including `expect`. The runner looks for two equal screenshots in a row, or records the last frame as unsettled if none match in 3 seconds. `compare` refuses traces of different plans. The default caption agent is pinned and runs with Claude's tools off. The capture removes only the runner it installed and locks the checkout it changes.
- [x] Builds, after the merge reviews: arrivals pair by plan position and count only when they classify as the expected state, and a position that one side reached alone makes the item changed. The tree diff runs even when the PNGs match, compares role and selection, and keys an element by `id` only when the `id` is unique in both trees. An unsettled frame makes a pair `inconclusive`. verify and review accept only a trace of the current plan. Captions cover only a changed pair that both sides reached. A profile `mask` lists screenshot rectangles that the runner paints gray. The capture refuses an existing runner file and a base checkout with uncommitted changes or ignored files in `VRT/UITests`.
- [x] Verification, unit: plan tests for a path that is a prefix of another context's path, and for the errors of every context in one plan. An injected per-context prefix filter and an injected shared entry-failure flag each failed them.
- [x] Verification, live: one capture of every context of `VRT/Flows` passes `flowreview verify`. Evidence: on `iphone-ax3-ja`, the plan has 3 paths with 12 steps, where the two per-context plans have 4 paths with 15 steps. All 15 arrivals reached their states. A warm capture took 203 s, where the `library` and `immich-pin` captures took 164 s and 252 s.
- [x] Verification, live: the workflow's capture and review steps, run locally with `origin/main` as base, write the review directory. Evidence: the three `run` steps of `flow-review.yml`, run verbatim with `origin/main` at ea66bbd as base, took 490 s and wrote `index.html` and 8 screenshots. Both sides passed 15 of 15 checks. All 6 states and 7 of 8 transitions are the same. `Close viewer` differs only in status bar pixels, by at most 2 of 255, and two head captures of the same commit differ there too.
- [x] Verification, live: with the runner waiting for a still screenshot, `Close viewer` is stable and the workflow's four `run` steps pass. Evidence: before the change, three captures of one commit gave three different `Close viewer` screenshots. After it, two captures gave byte-identical screenshots for all 15 arrivals, and the other 14 match the earlier captures. The four `run` steps, run verbatim with `origin/main` at 6eaa0f1 as base, took 653 s: head 248 s, base 403 s with a cold Rust build, review 2 s, and verify 1 s with 15 arrivals passed. All 6 states and 8 transitions are the same, base has no flows so the review skipped them, and the base checkout was left clean.
- [x] Verification, live: two captures of one commit review as same everywhere. Evidence: across six earlier captures of the same app, the tab bar buttons had ids in some and not in others with identical PNGs, and one capture showed the home indicator on three screens. With ids keyed only when unique in both trees and the indicator masked, two captures of e989c97's tree passed 15 of 15 arrivals each with no unsettled frame, and all 6 states and 8 transitions were the same. A capture of f99c65e matched them everywhere.
- [x] Verification, live: one workflow run on a pull request produces the review artifact. Evidence: the Flow review runs of #234 and #238 uploaded `flow-review-iphone-ax3-ja`.
- [x] Builds, after the first hosted review: `iphone-ax3-ja` sets review-only screenshot tolerance to 2. Evidence: an unchanged library screen's two Liquid Glass renderings differed at 399 of 3,162,132 pixels, with a maximum channel difference of 2 of 255.
- [x] Builds, after the first label-change review: the tree diff reports no changes for two trees that differ only in sibling order. Evidence: in that review, `library/gallery` was changed at its second launch, where XCUITest listed the library screen's two unnamed containers in the other order. The two trees were equal once siblings were sorted, and the other three gallery arrivals were byte-identical. Reviewed again, the gallery is same, and the PIN screen keeps the same 39 changes as before. `tree_diff_reports_nothing_when_only_sibling_order_differs` fails without the order-free comparison, without folding `-0` into `0`, and with an `id` present on one side only in that comparison. `tree_diff_reports_moves_that_a_sibling_reorder_could_hide` fails without the `id`s present in both trees in it.

## PR 6. Profiles side by side

- [x] Verification, CLI: a profile can use Japanese app labels with an English launch language, a mismatched label language fails check and plan, and `app_language` does not change the plan bytes. Evidence: `check_uses_app_language_for_labels_and_launch_language_for_traits`, `check_and_plan_reject_a_mismatched_app_language`, and `app_language_does_not_change_plan_bytes` in `tests/flowreview/cli.rs`.
- [x] Verification, CLI: `profiles` prints only ids in id order and reports invalid flow files like check. Evidence: `profiles_prints_ids_in_id_order` and `profiles_reports_load_errors_like_check` in `tests/flowreview/cli.rs`.
- [x] Verification, CLI: review pairs traces by profile regardless of argument order, rejects missing or duplicate profiles on either side, a side whose traces record two app revisions or share an uncommitted revision without its content, and profiles captured over different contexts, and includes both profiles in the page with shared screenshots. Caption covers the changed second profile and skips the unchanged first profile. Evidence: the multi-profile tests in `tests/flowreview/review.rs`.
- [x] Verification, live: every profile captures and passes `flowreview verify`. Evidence: on this Mac's simulator, main at dcdad1c and a head that renamed the PIN sign-in section header were captured with `iphone-ax3-ja`, `iphone-default-ja`, and `iphone-default-en`, and all six traces passed 15 of 15 arrivals. Every profile reviewed only `immich-pin/credentials` and `Verify with PIN` as changed. `iphone-ax3-ja` had 39 tree changes there, because the longer header wrapped and moved the form, and `iphone-default-ja` had 2, the header's removed and added text. `iphone-default-en` kept the Japanese labels, since the app has only a Japanese localization, and its screenshots differed from `iphone-default-ja` in glyph metrics and in the 12-hour clock of the viewer.
- [x] Verification, live: the page switches profiles while keeping the selected context, state, or transition when available. Evidence: on the page of that review, selecting `immich-pin/credentials` and then each profile in the switcher kept the state selected and showed that profile's screenshots, tree changes, and caption.
- [x] Verification, live: one hosted workflow run produces the `flow-review` artifact. Evidence: the Flow review run of #245 at ee3b58f captured base and head with all three profiles in one job and uploaded one `flow-review` artifact. Its page holds all three profiles, each comparing main at 8c8f1f3 with the pull request's merge at 0d33ca7, and each reviewed all 6 states and 8 transitions as same, as expected for a change that leaves the app alone.
