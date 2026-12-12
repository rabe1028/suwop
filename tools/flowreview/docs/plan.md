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
| 7. Saved base captures | `claude/flowreview-base-cache` | PR 6 | `tools/flowreview/docs/**`, `scripts/vrt/**`, `.github/workflows/flow-review.yml` |
| 8. Capture from shared simulator products | `claude/flowreview-prebuilt` | PR 7 | `project.yml`, `scripts/vrt/**`, `scripts/apple/simulator_products.py`, `scripts/apple/tests/**`, `tools/flowreview/docs/**`, `tools/flowreview/README.md` |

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
- [x] Verification, live: on the iOS Simulator from `VRT/environment.json`, every `immich-pin` and `library` path arrives. A deliberately wrong `identify` makes the step fail as the wrong state. Evidence: in PR 5, one capture of every context reached all 15 arrivals, and in PR 6 so did every profile. With the `identify` of `immich-pin/confirmation` and `immich-pin/verified` swapped in a copy of `VRT/Flows`, an `iphone-default-ja` capture of `immich-pin` at fb858dc failed 3 of 12 arrivals in `verify`. `Sign in` reached `immich-pin/verified` where `immich-pin/confirmation` was expected. The runner had seen the swapped rule hold for a moment and recorded an arrival, but the settled snapshot showed the confirmation dialog. `Cancel lock change` timed out on the verified sheet, which `verify` named `immich-pin/confirmation`, and the step after it did not run. The other 9 arrivals passed.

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
- [x] Builds, after the profile review: review compares a profile's base and head only when both record one `runner_sha`, and refuses a shared `runner_sha` that ends in `-dirty`. Evidence: `review_compares_a_pair_only_from_one_runner_build_with_its_content` in `tests/flowreview/review.rs` fails with either check removed. The three-profile traces of the PIN header rename, all captured with one runner at 982ae8d, still review.
- [x] Builds, after the profile review: tree changes list every change other than a frame first and frame changes last. Evidence: on the AX3 PIN screen of that review, the header's removed and added text came 37th and 38th, after 36 of the 37 frame changes, and now come first. `tree_fields_and_anonymous_siblings` fails without the order.

## PR 7. Saved base captures

- [x] Builds: a pull request reviews against base traces that main saved for the same app and runner inputs, and captures base only when none are saved. The capture stamps `runner_sha` with the runner inputs' digest, so such a pair passes review's runner check. Both jobs save only captures that `flowreview verify --settled` accepts for every profile. Evidence: `scripts/vrt/tests/test_flowreview_inputs.py` shows that equal inputs get one name in any commit, that edited, new, deleted, moved, nested, and newly present inputs change it, that other files and ignored files do not, that the checkout's index is left alone, and that the workflow's two path filters equal the inputs. Updating instead of adding all files, skipping the working tree, forcing ignored files in, or dropping an input from the lists each fails one of those tests.
- [x] Verification, before the change: a base from another hosted job reviews like a base from the same job. Evidence: the Flow review runs of #252 at f0e70d8 and #253 at 68fe80e captured one app, since nothing under the app or runner inputs changed from e6bbd24 to 961d53c. Reviewing each job's base against its own head and against the other job's base and head, with `runner_sha` set equal in copies, gave the same result: 14 of 14 items same in every profile, except `library/menu` and the transition into it in `iphone-ax3-ja` and `iphone-default-ja`. There, one capture in each profile, both from #253's job, caught the menu after its scroll indicator had faded, 9,936 and 11,228 pixels with a channel difference of up to 128. That screen also changed within #253's own review.
- [ ] Verification, live: a later run of one pull request restores the base its first run saved and skips the base capture.
- [ ] Verification, live: a push to main saves its captures, and the next pull request restores them.
- [ ] Builds: `library/menu` captures the same pixels every time, by waiting out the scroll indicator or masking it.

## PR 8. Capture from shared simulator products

- [x] Builds: the UI shards exclude the flow runner without removing it from the registered inventory. Evidence: `test_vrt_lanes.py` covers shard selection, lane validation, and aggregate coverage with the runner registered.
- [x] Builds: head runs the flow test from staged products without building, and a head source build doesn't copy the runner. Evidence: `test_flowreview_capture.py` checks the invocations and installed files, and `test_simulator_products.py` checks the prepared xctestrun's profile language and region and that the original xctestrun stays unchanged.
- [x] Builds: base gets head's runner and UI tests, then gets its files back after capture. Evidence: `test_flowreview_capture.py` covers both project layouts and verifies restoration after success, failure, and interruption.
- [x] Builds: a change to the runner runs CI's app jobs, and a runner copy left in `VRT/UITests` is not compiled. Evidence: `test_ci_scope.py` fails without the runner rule. With a leftover copy present, XcodeGen gives the runner 1 file reference and 2 build entries; without the `excludes` it gives 2 and 4.
- [x] Verification, live: a head capture from `make simulator-products` output passes `flowreview verify` for every profile, with the profile's language and region applied on the simulator. Evidence: at fb14339 on the local Mac, the products built in 224 s and the head captures took 204 s, 93 s, and 103 s for `iphone-ax3-ja`, `iphone-default-en`, and `iphone-default-ja`, each passing `verify --settled`. Reviewed against source-built captures of `origin/main` at 480d425, `iphone-default-en` and `iphone-default-ja` were 14 of 14 same. In `iphone-ax3-ja`, 12 of 14 were same, and `library/menu` and the transition into it differed only in a strip 9 pixels wide at the right edge, up to 128 per channel: the scroll indicator this plan records under PR 7. At 5edd1d9, before the locale fix, all 14 items of `iphone-default-en` changed: the viewer title read `2026年1月1日 9:00` from the products and `2026年1月1日 午前9:00` from source, because the products' `-AppleLocale ja_JP` launch argument kept the Japanese region.
- [x] Verification, live: a source capture passes `flowreview verify` on a base without the runner in `project.yml` and on a base with it. Evidence: `origin/main` at 480d425, without it, passed `verify --settled` in all three profiles with captures from 5edd1d9 and fb14339. 5edd1d9, with it, passed in `iphone-default-ja` in 260 s. `git status --ignored` of both base checkouts was empty afterwards.

## PR 9. Flow lanes in CI

- [x] Tests: `test_flowreview_ci.py` compares the head matrix with `flowreview profiles VRT/Flows` and checks that base captures use the iOS test build's Rust cache key and Cargo settings.
- [x] Tests: every flowreview input runs the app jobs, and changes just to documentation still skip them. Evidence: `test_flowreview_inputs.py` and `test_ci_scope.py`.
- [x] Tests: an unchanged app and a complete cache hit from one app revision need no macOS base captures. A missing profile or mismatched revision requires every profile to capture base from source. Only a complete set that passes settled verification is eligible for saving. Evidence: `test_flowreview_ci.py`.
- [x] Tests: the VRT gate requires a successful latest job for every exact head-lane name across paginated results. Missing, cancelled, failed, or skipped lanes fail the check. The review summary reports missing head profiles in both review modes. Evidence: `test_flowreview_ci.py`.
- [ ] Hosted: every `Flow <profile>` job finishes in under 15 minutes using the shared test build.
- [ ] Hosted: a `Flow base <profile>` job finishes in under 15 minutes when capturing from source.
- [ ] Hosted: a pull request with an unchanged app runs no `Flow base <profile>` job and uploads a head-only review artifact. Both review modes name any missing head traces in their summaries.
- [ ] Hosted: `Flow base save` saves one settled set on a main push, and a pull request that changes the app with the same runner inputs restores that set on Linux.
- [ ] Hosted: after a cache miss, `Flow review` saves one settled set for a pull request. An unsettled set is reviewed without saving a cache entry.

## PR 10. Matchers that are not exact

- [x] YAML accepts exact strings, substring and prefix maps, and both selection flags. It rejects malformed fields by name and still requires an ID, role, or label. Evidence is in `reads_string_forms_and_selected_flags`, `rejects_malformed_matcher_fields`, `rejects_matcher_without_id_role_or_label`, and `requires_language_for_labels`.
- [x] Plan JSON preserves the forms in arrivals, action targets, and probes. Those matchers round-trip through JSON in `round_trips_plan_matchers`.
- [x] Recorded trees match case-sensitive, literal strings and both selection states. Probe results distinguish the operator and selection state. Evidence is in `string_matchers_are_literal_and_case_sensitive_in_every_field`, `selection_filters_the_same_element_in_both_directions`, and `recorded_probes_distinguish_pattern_and_selection`.
- [x] `verify` passes a satisfying arrival and fails each unmet substring, prefix, or selection expectation independently, as shown by `verifies_each_new_expectation_against_the_arrived_tree`. `failed_checks_survive_identical_screenshots_and_profiles_must_match` covers review preserving the failed matcher.
- [x] On the simulator, on `iphone-default-ja`, a copy of the library flow used each new form in an `identify`, an `expect`, a `hittable` probe, a `wait`, and a `tap`. All 7 arrivals passed `verify`. Both `wait {…, selected: true}` and `wait {…, selected: false, present: false}` passed on the selected Library tab. A second copy gave each form a wrong value. `verify` then reported each wrong form in `expect` and in the probe as an unmet expectation, the wrong `contains` in `identify` as an unknown screen, and the wrong label `prefix` in a `tap` as `no element matches`. The arrivals that kept their correct forms still passed.
- [x] `wait`, `tap` and probes agree with `identify` and `expect`, because the runner decides a `contains`, `prefix` or `value` matcher on an app snapshot with the tree's comparison and then queries the matched elements by their actual text with `==`. A standalone Foundation check showed why no device operator serves. `BEGINSWITH` and `CONTAINS` match `Café` written with a combining accent against the precomposed `Café`, and miss the literal prefix `Cafe` of the combining form, while `==` compares literally. Both raise on an `NSNumber` value. On the simulator, the library copy's `wait` on `{id: {prefix: photo-3333}}`, on `{role: button, label: {prefix: UNSUPPORTED-VIDEO}}`, and with `selected: false` on the unselected photo button passed. A first version that also required the snapshot's element type, value and flags of each match found no photo button, so the query requires only the fields the matcher names. Writing `selected: false` as `isSelected == NO` found the unselected button.
- [x] An explicit null in `role`, `enabled`, `hittable` or `selected` is an error instead of an omitted check, as `rejects_malformed_matcher_fields` shows. A null in `id`, `label` or `value` is the text `null`, like any other plain scalar where the format expects a string.

## PR 11. Explicit isolation for launch fixtures

A context can opt in with `isolated: true` for arrivals that expect its states. Each path computes two classification scopes. The profile-wide scope includes every state the profile keeps. The launch-set scope includes those states in every non-isolated context and in isolated contexts whose launch set contains the path's original, ordered `launch` list. An isolated expected state selects the launch-set scope, and a non-isolated expected state selects the profile-wide scope. The expected state is the path's entry at launch and the edge's target at a step, including timed-out and failed snapshots. Verify, review, viewer data, and caption selection use the same arrival checks.

A context's launch set combines its own `launch` lists and the sets of its `via` source contexts to a fixed point. A transition can enter another isolated context when the target's launch set includes the source's entire set. This check runs before profile filtering. `immich-pin` inherits `library`'s launch list through `via: library/menu`, so the flows can use isolation and still return to `library/viewer`. The `iphone-default-ja` plan JSON is byte-identical after enabling isolation for these flows.

The first rule in `25f65e5` inferred scope from states reachable from the path's entry. The second, in `078a678`, excluded states reached exclusively from other fixtures. Both let a wrong screen pass when it matched the expected state and a shared error state reached only by another fixture. `7c490e1` kept the shared error eligible, but still let an isolated error overlay pass on a path with unrelated launch arguments even when the expected state was non-isolated. The profile-wide scope catches that overlap.

| Behavior | Test | Local change that made it fail |
| --- | --- | --- |
| Distinct isolated fixtures both pass with identical first and second screens. The same flows produce the same plan digest with isolation off. | `verify_accepts_identical_screens_in_isolated_contexts_with_distinct_launches` | Restore global classification for all contexts |
| Omitting `isolated` makes those arrivals ambiguous. | `verify_reports_ambiguity_when_contexts_omit_isolated` | Restore the inference from `078a678` |
| A shared error reachable only by the other fixture still makes an arrival ambiguous and excludes it from review comparison. The other fixture can transition out of isolation to reach the error. | `verify_and_review_reject_an_arrival_also_matching_a_shared_error` | Restore either reachability rule |
| A timed-out snapshot matching only that error names the shared state. | `verify_names_a_shared_error_in_a_timed_out_snapshot` | Restore either reachability rule |
| The same lock-error overlay makes a non-isolated launch and viewer step ambiguous while an isolated step passes. Viewer data shows the verdicts and review marks the viewer edge unreached in head. | `verify_and_review_choose_scope_for_each_expected_state` | Use the launch-set scope for every arrival, or select the scope from the path's entry for every step |
| Timed-out and action-failed snapshots at the non-isolated viewer report the same ambiguity. | `verify_uses_the_expected_scope_for_timed_out_and_failed_snapshots` | Use the launch-set scope for every arrival |
| A screen matching only another isolated fixture is unknown and reports its fingerprint. | `verify_reports_an_unknown_screen_if_only_another_isolated_context_matches` | Restore global classification for all contexts |
| Isolated contexts with equal launch lists compete. | `verify_reports_ambiguity_when_isolated_contexts_share_launch_arguments` | Scope isolated states by the entry context id |
| Each side's viewer data shows passing classifications for both fixture paths and marks the pairs as same. | `review_shows_isolated_fixture_classifications_on_both_sides` | Restore global classification for all contexts |
| Isolated states reached through two `via` entries classify on the inherited launch. The same screen identifies the other fixture's state on its path. | `verify_scopes_isolated_via_states_to_the_inherited_launch` | Compare only direct launches when scoping, or include isolated states in all scopes |
| An isolated `via` context can return to the isolated context that launched the path. | `check_accepts_a_return_from_an_isolated_via_context` | Restore the blanket rejection of incoming transitions |
| Check reports the position of a conditional transition and the inherited launch list that the isolated target lacks. | `check_reports_a_cross_context_transition_into_isolation_with_position` | Remove the incoming transition validation |
| Check reports the same positioned diagnostic when every profile drops the transition. | `check_reports_a_transition_into_isolation_dropped_by_all_profiles` | Run the isolation check only on transitions admitted by at least one profile |
| Check still reports it when every profile also drops the `via` entry that contributes the missing launch list. | `check_reports_a_transition_into_isolation_whose_inherited_entry_every_profile_drops` | Build launch sets only from unconditional entries |
| A non-isolated source can enter an isolated target with a strictly larger launch set. | `check_accepts_a_non_isolated_source_with_a_subset_of_launches` | Require equal launch sets |

The verify and viewer tests use synthetic traces and are in `tests/flowreview/review.rs`. The positioned validation tests are in `tests/flowreview/cli.rs`.

## PR 12. Forbidden elements at arrival

A state can declare `forbid` beside `identify` and `expect`. Launches and steps check it the first time `identify` holds, on each settle tree, on the snapshot tree, and on any app snapshot a probe takes while the snapshot's probes are recorded. A match saves the first offending tree as `trees/<path>-<step>-forbidden.json`; the arrival names it in `forbidden_tree`. The runner still captures the snapshot and follows the path. Verify and review match both saved trees themselves and fail the arrival if either contains a forbidden element. A named evidence tree without a match is an error.

Plan and trace stay at version 1. The plan omits empty `forbid` lists, and older traces without `forbidden_tree` still load. The existing Flow review cache key includes the runner and flows, so the rollout recaptures the base app with the new runner and head's plan when the previous key misses.

| Behavior | Test | Local change that made it fail |
| --- | --- | --- |
| A forbidden element in the launch evidence tree fails even with a clean snapshot. | `fails_when_only_the_saved_forbidden_tree_contains_a_match` | Skip the saved evidence tree |
| A forbidden element in the step snapshot fails with no separate evidence file. | `fails_when_only_the_snapshot_tree_contains_a_forbidden_match` | Skip matching the snapshot |
| A named evidence tree without a match is a trace error. | `rejects_a_saved_forbidden_tree_without_a_match` | Remove the empty evidence check |
| Launch and step snapshots without forbidden elements pass. | `passes_when_forbidden_matchers_are_absent` | Invert the matcher predicate |
| Check rejects both values of `hittable` in a forbidden matcher and names its position. | `check_rejects_hittable_in_forbid_matchers` | Remove the `hittable` check |
| Review reports the failed arrival, matcher and file even when the snapshots compare as the same. | `review_marks_an_arrival_with_a_forbidden_element_as_failing` | Ignore forbidden matches in the verdict |
| The plan carries the launch and step target's forbidden matchers and omits empty lists. | `plan_carries_forbid_for_launch_and_step_targets` | Omit launch and step target matchers in separate runs |

The Rust tests build their traces by hand, so the simulator proves the runner side. The proof uses `protected.yaml` from PR 13, which forbids the private filename and the raster on the locked screen, captured on `iphone-default-ja`:

- [x] On the unchanged app, `verify --settled` passed 7 of 7 arrivals.
- [x] The app was changed to keep a `protectedRaster` image on the relocked screen for 2 seconds. `verify` failed only the relock arrival, naming the raster in `trees/p01-3-forbidden.json` and in the snapshot tree. On the same build, the flow with those absences in `identify.none` instead of `forbid` passed 7 of 7, because the runner waited the 2 seconds out.
- [x] With the probe trees also checked, the same change with a 1 second linger failed only the relock arrival the same way. The runner saved `trees/p01-3-forbidden.json`, which only its observer writes, and the other 6 arrivals passed. Settling and the screenshot pair finish within that second, so the snapshot tree still showed the raster too. A clean snapshot with a forbidden first tree is covered by `fails_when_only_the_saved_forbidden_tree_contains_a_match`.
- [ ] Hosted: the Flow lanes pass with the new runner and stay under 15 minutes. This PR leaves the app unchanged, so CI uploads a head-only artifact and the two-sided comparison is first seen on the next app change.

## PR 13. Semantic search and protected photo tests as flows

Five flow files replace seven XCUITests. Each context is `isolated: true`, so fixtures that show the same screens do not compete, and each state has `only: {language: ja, text_size: L}`, the size the tests ran at, so only `iphone-default-ja` captures them.

- `semantic.yaml` and `semantic-failure.yaml` replace `testSearchTabSwitchesDimensionWithoutResumingPausedAnalysis` and `testUnreadablePhotoCanBeExcludedAndAnalysisContinues`.
- `protected.yaml` replaces `testLockedSurfaceDisclosesNoNamesOrRasterAndCloseRelocks`, `testDisplayButtonDoesNotUnprotectOrWriteMembership` and `testUnprotectButtonDoesNotReadOrDisplayImage`.
- `protected-product.yaml` replaces `testGalleryViewerProtectionPersistsOnlyTheDisplayedPhysicalCopy`, and `protected-product-cancel.yaml` replaces `testGalleryViewerFailedAuthenticationDoesNotPersistProtection`.

- [x] Each assertion is a matcher of the state the test checked it in, with the element type the test queried.
  - An absence a test checked right after a wait is in `forbid`, so a lingering element fails instead of delaying arrival.
  - An absence a test waited for, such as the filename after Unprotect, stays in `identify.none`.
  - Sheet states require `closeProtectedPhotos`, and the gallery and viewer states exclude it.
  - The name search state requires the `photoSearch` field.
- [x] A state is one checkpoint, so a test that waits for A, checks an absence, then waits for B became one state that waits for A and B and forbids the absence from there. Where that moved a check later than the test made it, PR 16 moved it back onto a `wait` action in the transition:
  - After Exclude, the transition waits for the skipped count and forbids Exclude on that tree, the point the test checked it. The state still waits for Resume as well, because analysis legitimately shows Pause until Resume appears, and forbids Exclude and Pause from its own arrival.
  - Both arrivals at 256 dimensions wait for Resume and forbid Pause from there. The query field moved to `expect`, because the test waited for it only on the first entry.
  - After a cancelled authentication, the transition waits for the error and checks Protect's absence and Retry's presence on that tree, the point the test checked both. The state repeats them from its own arrival.
  - After protecting, the state waits for the counters and a closed viewer and forbids the original tile from there. The surviving tile is an `expect`. The test allowed it 10 s, so a slow grid fails the flow rather than passing it.
- [x] Three assertions changed form:
  - The tests found the Search tab inside the tab bar. Matchers have no container, so a same-labelled toolbar button would also satisfy `library`. The next state's name search field proves that the tab opened.
  - The test waited for the viewer's Close button after protecting. The flow's tap waits for that button.
  - The test's wait for `protectExactSource` to disappear is a `wait` action inside the transition.
- [x] On the simulator, on `iphone-default-ja`, every repository flow passed `verify --settled`, 41 of 41 arrivals in 134 s of capture. That run predates the two wait actions above; PR 16 recaptures every flow.
- [x] The flows catch the behavior the tests guarded. One build combined four app changes:
  - `excludeFailed()` does nothing
  - `semanticSearch` loses its `disabled` modifier
  - the protected sheet's Close no longer closes the session
  - Unprotect also requests the image

  `verify` failed exactly four arrivals:
  - The exclusion step timed out at `semantic-failure/failed`, with `excludeFailedInference` forbidden.
  - `semantic/content-512` showed `semanticSearch` enabled, in both the first tree and the snapshot.
  - The close step timed out at `protected/previewing`, with the filename and raster forbidden.
  - `protected/unprotected` missed `reads=0`.

  The other 37 arrivals passed. That run used the previous revision of these flows. The current revision adds the disjointness requirements, and PR 16 moves two checkpoints onto wait actions. Every one of the four failure points stays in `identify`, `forbid`, `expect` or a wait check, and PR 16's first mutation build fires both wait checks.
- [x] `testSlowModelPreparationDoesNotBlockNameSearchOrGallery` stays an XCUITest. Its preparing state shows an indeterminate `ProgressView`, so the screenshot never settles and no base could be saved. `testBackgroundRelocksAnActuallyVisibleProtectedRaster` stays too, because flows cannot send the app to the background.
- [ ] Hosted: `Flow iphone-default-ja` stays under 15 minutes with the new paths, and the UI lanes no longer run the seven tests.

## PR 14. Checks at waits

A transition can wait for a preview, check that Share is enabled and the stale raster is absent, then wait for Close. The first sample that satisfies each checked wait goes to `trees/<path>-<step>-wait<action index>.json`. The step's `wait_trees` records these samples, including ones that pass. The runner continues the path. Verify and review confirm the wait target and evaluate the checks on the saved tree, so a later clean snapshot can still have a failed arrival.

Plan and trace stay at version 1. Empty wait check lists are omitted from the plan, and older traces can omit `wait_trees`. The base cache key includes head's runner and flows. A cache miss captures the base app using head's plan and runner.

| Contract | Rust test | Local revert |
| --- | --- | --- |
| A clean arrival still fails for a stale element on the wait tree. | `wait_forbid_fails_even_when_the_arrival_is_clean` | Skip forbidden matches |
| A missing expectation fails on the wait tree. | `wait_expect_fails_when_the_expected_element_is_missing` | Skip unmet expectations |
| Passing checks use each wait's own tree for presence or absence. | `wait_checks_pass_on_their_own_trees` | Reverse check polarity |
| A completed checked wait requires evidence. | `wait_with_checks_requires_a_saved_tree` | Ignore the missing entry |
| The evidence must satisfy the wait. | `wait_tree_must_satisfy_the_wait` | Skip the target check |
| A checked wait accepts evidence with only the tree root. | `checked_wait_evidence_needs_only_the_tree_root` | Read it as an arrival snapshot tree with probes |
| Each completed checked wait names its own evidence file. | `wait_tree_filename_must_match_its_path_step_and_action` | Skip the filename check |
| Extra keys invalidate the trace. | `wait_tree_keys_must_be_completed_checked_actions` | Ignore the remaining keys |
| A wait tree reached through a link, to another wait's tree or outside the trace, invalidates the trace. | `wait_tree_must_not_resolve_through_a_link` | Skip the resolved path check |
| An action timeout retains evidence from completed waits. | `wait_timeout_keeps_checks_for_completed_actions` | Require evidence from the timed-out action |
| An arrival timeout still reports failed checks from completed waits, including the step's last action. | `arrival_timeout_reports_failed_checks_from_earlier_waits` | Treat the last action as incomplete when the arrival times out |
| Other actions reject either key, including empty lists. | `check_rejects_wait_checks_on_other_actions` | Remove each key's ownership check |
| Both check lists reject `hittable`. | `check_rejects_hittable_in_wait_checks` | Disable each list's diagnostic |
| Wait targets can use `hittable` when both check lists are empty. | `check_rejects_hittable_only_on_checked_wait_targets` | Remove the checked target diagnostic |
| Review fails the arrival even when the snapshots compare as the same. | `review_marks_a_wait_check_failure_as_a_failing_arrival` | Ignore the wait failures in the verdict |
| The plan carries the checks and preserves bytes for an unchecked wait. | `plan_carries_wait_checks_and_omits_empty_lists` | Drop a populated list or serialize an empty one |

The Rust tests use hand-built traces. The simulator results below were recorded on `iphone-default-ja` with the runner at `60ff22f`, which decides a checked wait from one snapshot. The runner at `07c2664` gave the same verdicts.

- [x] With the new runner, every repository flow passed `verify --settled`, 41 of 41 arrivals. None of them uses a wait check yet.
- [x] A copy of `protected.yaml` makes the locked state wait out the private filename and the raster with `identify.none`. The Close transition then waits for the unlock button, with the raster in the wait's `forbid`. On the unchanged app it passed 7 of 7 arrivals.
- [x] The app was changed to keep a raster on the relocked screen for 1 second.
  - The copy failed only the relock arrival, on `wait action 1` and the raster in `trees/p01-3-wait1.json`.
  - The arrival itself reached the locked state with a clean snapshot, because `identify.none` waited the raster out.
  - On the same build, the copy without the wait's `forbid` passed 7 of 7.

  Only the wait check sees a leak that has cleared by the time the state is identified.
- [ ] Hosted: the Flow lanes pass with the new runner, review pairs the base and head captures when the app changes, and each job stays under 15 minutes.

## PR 15. Sharded Flow lanes

`VRT/flow-shards.json` supplies the head and cache-miss base matrices, the VRT gate's expected names, and the cap check. AX3 Japanese and default English run in one shard each, and default Japanese in two. A migration that adds arrivals raises its profile's count in the same change. Each shard takes whole paths, assigning the longest first to the shard with the fewest planned arrivals. A path weighs one launch plus its steps. Equal weights keep plan order and equal shard loads favor the lower number.

The runner hashes the full version 1 plan and takes a separate list of path IDs. Linux downloads each artifact into a directory named for its profile and shard. The merge requires exactly the expected artifact names, the full plan digest, common provenance, and each shard's assigned paths in plan order. It copies the evidence referenced by each trace from that shard's directory. Head merge verifies the merged traces. Review merges newly captured base traces before settled verification, saving and pairing. Whole-profile traces and saved base captures keep their version 1 format.

`make check` caps shards at 25 planned arrivals. The slowest measured lane is a base shard on a cache miss, which also builds Rust and the app from source. On run 48896135970 the AX3 Japanese base shard took 624 s for 15 arrivals, and its head shard captured the same 15 arrivals in 213 s, 14.2 s each. That leaves 411 s outside arrivals, so 25 arrivals project `411 s + 25 × 14.2 s = 766 s`, about 2 minutes 14 seconds under the 15-minute limit. A cap of 30 would project 837 s, too close to absorb runner variance. At that revision the shards had 15 arrivals for AX3 Japanese, 15 for default English, and 22 and 19 for default Japanese.

| Contract | Test | Local revert |
| --- | --- | --- |
| Whole paths balance by arrivals and retain plan order. | `splits_whole_paths_by_arrivals_in_stable_plan_order` | Skip longest-first sorting or always assign to the first shard |
| Merge preserves the original path order and copies only referenced evidence from its shard. | `merges_version_one_traces_and_evidence_in_plan_order` | Reverse the merged path order, skip copying evidence, or pool both shards' files |
| Merge rejects different plan digests. | `rejects_a_shard_with_another_plan_digest` | Skip the digest comparison |
| Merge rejects overlapping paths. | `rejects_a_path_in_two_shards` | Let a shard accept a path assigned to another shard |
| Merge rejects a missing path. | `rejects_a_missing_path` | Let a shard omit assigned paths |
| A whole-profile trace and an empty shard fail even with complete overall coverage. | `rejects_a_full_trace_followed_by_an_empty_shard` | Restore whole-profile path checks in place of per-shard checks |
| Each shard records its paths in plan order. | `rejects_shard_paths_out_of_plan_order` | Restore whole-profile path checks in place of per-shard checks |
| A wait tree or screenshot found only in the other shard cannot satisfy a reference. | `rejects_a_wait_tree_present_only_in_another_shard`, `rejects_a_screenshot_present_only_in_another_shard` | Restore copying all files from pooled shard directories |
| Merge rejects mixed app revisions. | `rejects_shards_from_different_app_revisions` | Skip comparing shard provenance |
| The cap names the over-budget shard and passes when another shard is added. | `check_names_the_over_cap_shard_and_passes_after_adding_one` | Disable the cap check |
| CI emits all shard rows and rejects zero counts. | `test_matrix_output_names_every_shard_once`, `test_invalid_shard_count_cannot_create_an_empty_matrix` | Emit one row per profile or allow zero |
| CI rejects missing and unexpected shard artifacts before merging. | `test_merge_rejects_a_missing_shard_artifact`, `test_merge_rejects_an_extra_shard_artifact` | Disable the artifact inventory check |
| A base cache miss schedules the full matrix. | `FlowReviewBaseTest` cache-miss and invalid-restore tests | Return unsharded profile IDs |
| The gate requires each named head shard to succeed. | `FlowReviewVerifiedTest` | Use unsharded names, accept missing jobs, or accept unsuccessful conclusions |
| Head verifies only merged traces and propagates verification failures. | `test_head_verification_uses_only_successfully_merged_traces`, `test_head_merge_fails_if_whole_profile_verification_fails` | Verify a failed merge or ignore a verification failure |
| Base leaves settled verification to the cache step. | `test_base_merge_leaves_settled_verification_to_the_cache_step` | Run head verification during base merge |
| Capture passes the selected IDs separately from the full plan. | `test_shard_selection_uses_the_full_plan_and_reaches_the_runner` | Drop the runner's selection environment variable |

- [x] Local simulator run for the original sharding change. `iphone-default-ja` captured as shard 1 of 2 with paths `p01`, `p03`, `p04`, `p05` and `p07` in 95 s, and as shard 2 of 2 with `p02`, `p06`, `p08` and `p09` in 87 s. `flowreview merge` joined them, and the merged trace passed `verify --settled` with 41 of 41 arrivals.
- [ ] Hosted: all head shards and cache-miss base shards finish under 15 minutes. `Flow head merge` and `VRT gate` pass, `Flow review` pairs whole-profile traces, and a settled set saves and restores through the existing base cache. On a main push, `Flow base save` saves the whole verified set.
## PR 16. Selected originals, Live Photo records and gallery selection as flows

Thirteen flow files replace twelve XCUITests from nine classes; two of those classes lose their last test. Each context is `isolated: true`. The two AX3 contexts keep `only: {language: ja, text_size: AX3}`, whose profile already supplies `--large-text`, and `gallery-selection.yaml` keeps `{language: ja, text_size: L}`. The other ten L-size contexts pin `{language: en, text_size: L}`, which is `iphone-default-en`. That pin balances capture time across the Flow lanes and is not about language: the profile sets an en-US device locale but keeps `app_language: ja`, so every label these flows match is the same Japanese string the tests asserted.

- `ordinary-selected.yaml` replaces `testActualSourceSwitchKeepsAppleOperationsSeparateFromReadOnlyImmich`, `ordinary-selected-rejected.yaml` replaces `testRejectedRasterShowsGuidanceInsteadOfIndefiniteLoading`, and `ordinary-selected-read-failure.yaml` replaces `testReadFailureRevokesTheSelectedProofAndKeepsIndependentAppleAvailable`.
- `live-outside-pin.yaml` and `live-new-intent.yaml` replace `testOutsidePINShowsOnlyGenericDiscoveryThenFreshProof` and `testAX3NewIntentDraftIncludesEveryPhysicalResourceAfterDismissal`, and `live-placement-cleanup.yaml` replaces `testAX3RetryForwardsOnlyRetainedCaptureAndNeverPromisesWriteResume`. `live-stop-read.yaml` covers the screens of `testOutsidePINCanExplicitlyStopRead`, which stays an XCUITest for one frame predicate.
- `apple-trash.yaml` replaces `testAppleOnlyPhotoInfoExposesDestinationSpecificDeletionAndDisablesWhenBusy`, `editor-cancel.yaml` replaces `testCancelClosesWithoutReturningADraft`, and `external-import-dismiss.yaml` replaces `testDismissBeforeSubmissionDiscardsOnlyUnsubmittedStaging`.
- `apple-visibility-hidden.yaml` replaces `testOpenInfoRemovesNamesLocationAndResourcesAfterHiddenRefresh`, `gallery-selection.yaml` replaces `testActualGallerySelectionAcrossCatalogTransitions`, and `organization-revocation.yaml` replaces `testActualOpenReviewRevocationRejectsOldRaster`.

- [x] The flows preserve the assertion checkpoints described here, with the launch and reachability gaps below. Checked waits use the runner's 15-second step timeout. The deleted tests used 5 seconds for source choices and the AX3 draft receipt, 10 seconds for the source rasters and the editor and import receipts, and 15 seconds for the Organization warning. The cleanup and playback tests read their receipts immediately after tapping. The new contexts have 13 checked waits in 11 transitions, with 14 `forbid` and 19 `expect` matchers.
  - Switching the source checks the read-only badge's absence and both enabled Apple operations on the first tree that carries the Apple raster, and switching back checks the badge and the two disabled operations on the Immich raster. Each menu choice is also checked for being enabled before it is tapped, as the test did.
  - Organization checks for the absence of the old raster on the first tree with the revocation warning. Cleanup and no-PIN playback check the first tree where the pre-tap receipt is gone, including the forwarded capture ID, disabled Retry and cleanup status, or the playback receipt and absence of history and locked or cross-account controls.
  - After the gallery's `名前順` sort, the flow polls the count and both tiles' selection. It checks `fixtureFavoriteWrites` reading `1` before opening the second favorite menu, so the arrival's `2` proves that tap wrote once.
  - `editor-cancel` and `external-import-dismiss` check the fixture receipt's value on the tree that first carries it, so a transient `pending` or `submitted` fails instead of being waited out.
  - The two Batch 1 checkpoints the earlier review left late moved the same way: `semantic-failure` checks Exclude's absence on the tree that first shows the skipped count, and `protected-product-cancel` checks Protect's absence and Retry's presence on the tree that first shows the error.
- [x] Arrival classifiers encode readiness, with closing assertions in state `forbid` and `expect` lists. This batch has 37 `forbid` matchers over 16 of 43 states, 18 `expect` over 10 states, and 17 `identify.none` entries.
- [x] Launch arrivals have no action to carry a first-tree check. These gaps concern fixture or info loading time. The flows check the guarded product behavior at its own checkpoints.
  - `gallery-selection/library` and `organization-revocation/browser` can pass if `fixtureNativeContentSize` is absent on the first tree with the first tile or the Organization navigation bar, respectively, and appears as `large` by the snapshot. Both flows still forbid `pending` and `AX3` from the start of arrival.
  - `live-outside-pin/discovery` and `live-placement-cleanup/retryable` identify on the test's own wait target plus the synthetic receipt that renders with it. If that receipt arrives after the target, a locked Play or Stop Read control that appears and clears in between is not seen, because their seven and one forbidden elements are checked from the first tree that has both. `live-placement-cleanup/retryable` also checks the no-resume notice and Retry's enablement on the snapshot, where they can recover after the test's point. Hittability moved to the tap that follows, which is what the test used it for.
  - `apple-visibility-hidden/info` can pass if the coordinate appears after the private filename. The test required the coordinate when the filename first appeared. The hidden arrival checks that both are gone after the hide.
- [x] States of one context stay disjoint on positive facts the screen already carries, so a stale element cannot satisfy two of them. `ordinary-selected` separates its two viewers by `previewSource`'s own label prefix rather than by the read-only badge's absence; `live-new-intent` separates history from draft by the synthetic action label and the draft's Confirm button; `live-placement-cleanup` separates its two states by the callback label; `organization-revocation` separates members from revoked by the viewer's Close button and the revocation text together. Only `apple-trash`, `apple-visibility-hidden` and `organization-revocation/members` needed a `none` entry, each for an element no positive fact distinguishes. No app identifier was added: the `見つける` navigation bar was already unique to the browser, and the deleted queries' element roles carried over, including the Organization collection view and the draft's deliberate `.any` lookup.
- [x] `apple-trash/single` and `apple-trash/busy` keep the two-copy delete button in `identify.none`, so a two-copy button and an Immich Trash action that appear beside the single-copy button and clear again are waited out instead of failing. The deleted test checked Immich Trash's absence as soon as the single-copy button had its expected enablement. An independent fixture marker for the copy count would let both states forbid the wrong actions from arrival.
- [x] `apple-trash/multiple` forbids the single-copy delete button. `PhotoInfo` builds one Apple delete button per Apple section and chooses its title from the number of Apple assets. With two copies, only the two-copy title can appear.
- [x] `LivePlacementHistoryUITests.testOutsidePINCanExplicitlyStopRead` keeps the discovery button stable across two polls, inside the collection's viewport and above the fixture footer at L size, and `testAX3HistoryAndOrdinaryActionsRemainReachable` keeps the same predicate at AX3. `OrdinarySelectedUITests.testReadOnlyOriginalRendersWithoutGrantingOperations` keeps the standard-size viewer's Close frame nonempty and inside the window, and `testLargeTextReadOnlyOriginalKeepsPreviewAndCloseReachable` keeps the AX3 frame comparison. The AX3 draft flow waits for the first and last destinations to be hittable in place. The deleted test scrolled to reach them, so a taller row that moves a destination offscreen makes the flow fail even when scrolling would reach it. The retained Organization tests through Collections still check the 24-by-24-point visible area for the group and member taps.
- [x] `AppleVisibilityActionsUITests.testHideConfirmationCancellationKeepsPhotoAndCreatesNoHistory` stays an XCUITest. Its confirmation exists only while the library prepares the change, so the gallery's progress spinner animates behind the alert; the arrival classified as the state but failed `verify --settled`, and no base could be saved. Without that state a flow would drop the test's check that the confirmation never names `PRIVATE-PRODUCT.JPG`.
- [x] These flows outgrow one English shard and two Japanese shards under the 25-arrival cap, so `VRT/flow-shards.json` raises `iphone-default-en` to two and `iphone-default-ja` to three. `make check` accepts 20 planned arrivals for AX3 Japanese, 22 and 22 for default English, and 18, 19 and 18 for default Japanese.
- [x] On the simulator, with this commit's flows and app, freshly built on top of the shard merge `e0503507`, every repository flow passed `verify --settled` on each profile it is captured on: 44 of 44 arrivals on `iphone-default-en` in 168 s of capture, 55 of 55 on `iphone-default-ja` in 164 s, and 20 of 20 on `iphone-ax3-ja` in 145 s. Each completed checked wait saved its own tree. The ten English-pinned flows match their Japanese labels unchanged there, including the `37.12345` coordinate that a device locale could have reformatted.
- [x] The flows catch what the tests guarded.
  - Three earlier builds ran against the flows at `69000550`, which this commit only adds checks to. They broke these behaviors:
    - Nine changes together: Share enabled on a read-only Immich original, the read-only badge on every presentation, the editor's and the import's receipts held for 1 s, the cleanup's retry state and the draft receipt delayed 1 s, every gallery row marked selected while anything was, Exclude surviving the skipped count, and Protect beside the authentication error. They failed 7 of 44 arrivals on `iphone-default-en`, 9 of 55 on `iphone-default-ja` and 2 of 20 on `iphone-ax3-ja`. Six of those 18 were later gallery steps that did not run after a timeout. Eleven checked waits named their own tree, four of them on arrivals whose snapshot was clean.
    - Four changes together: a stale `このコピーを表示できません` in the member list, a stale `PRIVATE-` name and `37.123450` coordinate under the hidden-source fixture, a single-copy delete button beside the two-copy one, and every source choice disabled for the first 2 s a menu is open. They failed 2 of 44 arrivals on `iphone-default-en`. Copies of the three affected flows without their disjointness entries failed 3 of 8 arrivals on ambiguous screens: `multiple` with `single`, `hidden` with `info`, and `members` with `revoked`.
    - One change, the Immich choice never selectable again, failed its enablement check on `trees/p01-3-wait1.json`.
  - One build with this commit's flows broke four checkpoints the review found late. Each arrival still reached its expected state, and only its checked wait failed:
    - The revoked viewer shows the old raster beside the warning for 1 s before Close appears. `organization-revocation/revoked` on `iphone-default-en` failed wait 1, which forbids `photoPreview`, in `trees/p14-2-wait1.json`.
    - The first playback response is `PLAY locked-parent` with the locked play button for 1 s. `live-outside-pin/played` on `iphone-default-en` failed wait 1, on both the forbidden button and the expected response, in `trees/p08-2-wait1.json`.
    - The write count reads `0` after the name sort until the second favorite. `gallery-selection/name-sorted` on `iphone-default-ja` failed wait 8 in `trees/p01-7-wait8.json`, while its arrival read `2`.
    - The cleanup forwards a wrong capture ID for 1 s. `live-placement-cleanup/retried` on `iphone-ax3-ja` failed wait 1 in `trees/p05-1-wait1.json`.
    - No other arrival failed: 2 of 44, 1 of 55 and 1 of 20.
  - A second build with this commit's flows adds the single-copy delete button beside the two-copy one. `apple-trash/multiple` still classified, and its state `forbid` found the button on the first tree and on the snapshot. 1 of 3 arrivals failed.
  - Each build was reverted with an asserted script, and `git status` showed no app change before the commit.
- [ ] Hosted: every Flow shard stays under 15 minutes with the new paths, `Flow head merge` and the `VRT gate` pass, and the UI lanes no longer run the twelve tests.

## PR 17. Immich visibility as flows

Five flow files replace seven XCUITests from three classes, and `ImmichVisibilityRosterUITests` loses its last test. Each context is `isolated: true` and pins `{language: en, text_size: L}`, which is `iphone-default-en` with the app still in Japanese, so every label is the string the tests asserted. The pin balances the Flow lanes.

- `immich-visibility.yaml` replaces `testGalleryDisplayedSourceLockThenExplicitArchiveNeverRestoresAlbums`, `testInteractiveConfirmationDismissalDoesNotCreateIntentOrMutation` and `testNewlyLockedRowAppearsAndTimelineUnlockRemovesItsPreviewWithoutReauthentication`. Its three paths share the first transition, from the viewer menu through the PIN sign-in to the lock confirmation, so the last two tests' paths also carry the first test's menu, sign-in and confirmation checks.
- `immich-visibility-reject.yaml` replaces `testFailedUnwrittenIntentCanRestoreItsRowWithExplicitRefreshAndNoNewPIN`, and `immich-visibility-locked-video.yaml` replaces `testSelectedVideoExplicitTimelineDoesNotChooseAdjacentArchive`.
- `immich-visibility-stack.yaml` replaces `testOrdinaryStackedPhotoDisablesLockAndExplainsBeforeAnyPINOrConfirmation`, and `immich-visibility-unsupported.yaml` replaces `testUnsupportedWriteServerDisablesOrdinaryLockBeforeAnyPIN`.

- [x] The new contexts have 16 checked waits in 8 transitions, with 20 `forbid` and 21 `expect` matchers.
  - `revealVerificationEntry` revealed the PIN-check item, checked its label and enablement, revealed the guidance, and then revealed the item again before checking for the sign-in form and both confirm actions. In `immich-visibility`, wait 2 checks the label and enablement on the first tree with the item. Wait 3 waits for the exact guidance label. Wait 4 waits for the item to be hittable, and wait 5 checks that the sign-in form and both confirm actions are absent on the next matching tree.
  - `immich-visibility-stack` and `immich-visibility-unsupported` check the lock item's disablement on the first tree that has it (wait 2). Wait 3 checks for absence of sign-in on the first tree with the exact reason or guidance. Stack also checks for the PIN field and Confirm to be absent there. The `menu` states keep those forbids from the first tree that meets their `identify` through the snapshot.
  - Sign-in enablement is checked on the first tree with the sign-in button after typing the PIN. This is wait 10 from the viewer and wait 6 from the records in the archive and locked-video paths. The native helper checked enablement after its attempts to reveal the button.
  - The native `confirm` helper waited for the enabled, hittable action before reading the title, album disclosure, continuing-access lines or their absence, and the action label. The flows sample readiness and disclosure separately. An unchecked wait samples enabled and hittable Confirm, then the checked wait samples those texts on the next tree with enabled Confirm. The checked waits are 13 for lock and 10 for both archive and the locked video's timeline change.
  - Rows. Wait 1 of the timeline change checks the row's Timeline action on the first tree with the raster. On the first tree without the preview, wait 6 there and wait 15 in `immich-visibility-reject` forbid Timeline, Archive, the raster, the sign-in button and the PIN field, as `assertRemoved` did. The reject wait also expects Refresh, which the test read at once. Refresh's wait 1 forbids the PIN field on the first tree that shows the preview again.
  - The closing gallery states pair the fixture polls with the enabled, hittable `galleryOptions` used by the native return helper. `gallery-archived`, `gallery-timeline` and the two `gallery-end` states use `identify.none` for the sheet's Close and any viewer Close on the path. `gallery-timeline` also requires the fixture's `source=timeline`. `gallery-locked` forbids the photo tile from its first tree, where the test read it after its last poll.
- [x] Each difference in timing or reach is named. Checked waits and arrivals use the runner's 15-second step timeout. The tests used 5 seconds for the unsupported lock item, its guidance and the Stack reason, and 10 seconds for the tile, the edit button, the sign-in form, Confirm, rows, the raster, the last-observed text and the counters. They read the Stack lock item, the Timeline action beside the raster and Refresh immediately.
  - The tests revealed the menu item and sign-in button by scrolling, up to five swipes for sign-in. The flows wait for the menu item to be hittable in place and read sign-in enablement on its first presence after the PIN, without scrolling. Wait 10 or wait 6 catches a disabled button before the enabled tap can wait it out.
  - The viewer Stack reason and unsupported-server guidance use `hittable` in `menu.identify`. A tap at the element's center must reach it. That is at least as strict as the deleted frame check, which required only a nonempty frame intersecting the app.
  - The dismissal test dragged from the confirmation title's center. The runner's `back` drags from 12% of the screen height to 90% at 750 points per second. The flows also close the stack and unsupported menus with `back`, where the tests tapped at (0.1, 0.2) or tapped the viewer's Close twice.
  - `RecordsMenuNavigation.swift` revealed each records menu item by scrolling until it was fully visible inside the clipped menu viewport with a 12-point vertical inset, then required it to be enabled and hittable. The flow taps use the runner's reachability rules and can succeed with a partially visible target whose center is hittable.
  - On the archive path, the flow requires the viewer's Close after the lock sheet dismisses. `returnFromLockedViewerToGallery` accepted a direct return to the gallery and retried an absorbed Close tap. The flow waits once for an enabled, hittable Close and taps it once. The Roster tests tapped Close only if it existed, while the two flows require it.
- [x] Launch arrivals have no action to carry a first-tree check. The moved tests checked nothing at launch beyond waiting for the tile or the gallery menu, so nothing is lost.
- [x] State classification uses text, controls and fixture values from the expected screens. The disjointness entries, beyond the tests' own wait targets, are these:
  - `immich-visibility`: both confirmation titles, `最後に確認した表示先: ロック` in `locked`, `ロック → アーカイブ` and the empty-list message in `archived`, and `ロック → タイムライン` in `unlocked`.
  - `immich-visibility-reject`: `writes=0` in `gallery`, the empty-list message in `removed`, and `VISIBLE-IMMICH.JPG` in `restored`.
  - `immich-visibility-locked-video`: `source=locked` in `gallery`, the title in `confirmation`, and the empty-list message in `observed`.
  - The reject app renders the empty-list message and the row in exclusive branches (`App/ImmichLockedPhotosView.swift:193–224`). A tree with enabled Refresh, the empty message, the preview and the filename matches both `identify` clauses and is ambiguous. With enabled Refresh and the empty message, a stale preview alone or filename alone classifies as `removed` and fails its `forbid`. With the preview and filename plus a stale empty message but without enabled Refresh, the tree classifies as `restored` and fails its `forbid`. The clean removed and restored trees pass those checks. The filename forbid enforces the whole-row absence in `removed`. Native `assertRemoved` checked the preview, destination actions, raster, sign-in button and PIN field explicitly.
  - No accessibility identifier was added.
- [x] Seven tests stay native:
  - `testLostResponseHistoryIsInspectOnlyAndBackgroundHidesVisiblePrivateRaster` and `testBackgroundDuringConfirmationCancelsNativeSheetAndDoesNotCreateIntent` send the app to the background. Through `revealVerificationEntry`, they also keep the PIN-check guidance's nonempty frame inside the app, which the flows match by label only.
  - `testLiveSourceHasVisibleUnsupportedReasonAndCannotOpenMutation` keeps a visible, nonempty frame for the Live Photo menu reason.
  - `testLockedStackedPhotoDisablesBothDestinationsWithoutFurtherPINOrConfirmation` keeps the same frame check on the locked row's reason.
  - `testAX3UnsupportedWriteServerKeepsPreviewAndCloseReachableAfterScrolling`, `testAX3SelectedVideoDisclosureCancelLockAndExplicitArchive` and `testAX3LinkedSelectedObservationGuidanceAndActionsRemainReachable` need scrolling to reach their targets and frame comparisons at AX3.
- [x] `VRT/flow-shards.json` raises `iphone-default-en` to three shards. `make check` accepts 20 planned arrivals for AX3 Japanese, 25, 24 and 24 for default English, and 18, 19 and 18 for default Japanese.
- [x] Simulator capture of every repository flow, one profile at a time, each with `verify --settled`. The products were built from commit `354b48f`, which carries the review fixes and main through #271. 73 of 73 arrivals passed on `iphone-default-en` in 489 s of capture, 55 of 55 on `iphone-default-ja` in 236 s, and 20 of 20 on `iphone-ax3-ja` in 165 s. Each completed checked wait saved its own tree. The first captures, at `534a04f5` before the review fixes and before #271, passed the same arrivals in 446 s, 184 s and 180 s.
- [x] The flows catch what the tests guarded. Three mutated builds show it. Each was reverted with its asserted script, and `git status` showed no app change afterwards.
  - The first build, from `534a04f5` plus an asserted edit script, broke these behaviors together. Each transient break lasted about 1 s, so the arrival snapshots stayed clean. Its wait numbers are those of the flows at `534a04f5`. The review fixes later split the PIN menu's checkpoint, which renumbered the later waits of `p05`, `p06` and `p07` step 1.
    - The PIN-check menu item showed another label, and the ordinary lock item had the opposite enablement.
    - Sign-in stayed disabled after the six-digit PIN.
    - The disclosure lacked its no-restore sentence after Confirm became ready.
    - The row's Timeline action lost its identifier from the preview tap until after the raster appeared.
    - An emptied list kept an Archive button, and a new row showed a PIN field.
    - For disjointness, these stale elements persisted. The confirmation showed the last-observed text for its destination. The history showed the other way out of Locked beside `タイムライン` or `アーカイブ`, and a preview beside `アーカイブ`. The gallery kept a tile and a preview while the photo was locked, and a Confirm button while the video was back on the timeline.
  - On `iphone-default-en` the first build failed 11 of 73 arrivals, all in these contexts. Each still reached its expected state, and failed only where intended:
    - `p05`, `p06` and `p07` step 1 at waits 3, 8 and 11.
    - `p06` step 4 and `p08` step 1 at waits 6 and 10.
    - `p07` step 3 at waits 1 and 6.
    - `p09` step 1 at wait 15, and `p09` step 2 at wait 1.
    - `p10` and `p11` step 1 at wait 2.
    - `p06` step 3, `gallery-locked`, on its state `forbid` for the stale tile, in `trees/p06-3-forbidden.json` and on the snapshot.
    - Every one of the 13 checked waits of that version failed. No arrival in another context failed, including `library` and `immich-pin`, which share these screens.
  - On the first build, a copy of the context without each disjointness entry reached an ambiguous screen. A copy plans one context, so its `p01`, `p02` and `p03` are `p05`, `p06` and `p07` above:
    - The lock title: `p02` step 4 also matched `lock-confirmation`.
    - The archive title: `p01`, `p02` and `p03` step 1 also matched `archive-confirmation`.
    - `最後に確認した表示先: ロック`: `p02` step 5 also matched `locked`.
    - `ロック → アーカイブ`: `p03` step 3 also matched `archived`.
    - The empty-list message in `archived`: `p02` step 4 also matched `archived`.
    - `ロック → タイムライン`: `p02` step 5 also matched `unlocked`.
    - In `immich-visibility-reject`, `writes=0`, the empty-list message and `VISIBLE-IMMICH.JPG` made step 3 match `gallery`, step 2 `removed`, and step 3 `restored`.
    - In `immich-visibility-locked-video`, `source=locked`, the title and the empty-list message made step 3 match `gallery`, step 3 `confirmation`, and step 1 `observed`.
    - Three copy captures stopped before their ambiguous arrival and were captured again from the same products. The lock-title copy lost a tap on the menu item to the 1 s menu change. The restored-name copy's Timeline tap opened the preview, because the stale PIN field vanished above the buttons. The archive-title copy's simulator failed to boot. The lock-title rerun lost `p03` to the same menu change after its ambiguous `p02` step 4.
  - The second build, from `354b48f`, broke the checkpoints the review fixes added. On `iphone-default-en` it failed 7 of 73 arrivals in 464 s of capture, each where intended, and no arrival in another context:
    - In the PIN menu, the guidance appeared about 1 s after the item, together with a sign-in email field for about 1 s. `p05`, `p06` and `p07` step 1 reached `lock-confirmation` and failed at wait 5 on the field.
    - The Stack reason and the unsupported guidance appeared together with an email field for about 1 s, while the lock item's identifier was briefly replaced. `p10` and `p11` step 1 reached `menu` and failed at wait 3 on the field. Before the fixes, `menu` identified only once the item was back and the field gone, so those arrivals would have passed.
    - The rejected row's filename stayed for about 1 s after its preview went away. `p09` step 1 classified as `removed` and failed its filename `forbid`.
    - The gallery's options button stayed disabled after the locked video returned to the timeline. `p08` step 3 timed out on an unknown screen whose fixture counters read `source=timeline`, `attempts=1` and `kind=VIDEO`, all that `gallery-end` matched before the fixes.
  - The third build, from `354b48f`, moved the viewer menu's Stack reason and unsupported guidance offscreen and hid the cells' other accessibility elements, so the only elements with those labels had frames at y = 4096. The labels still matched, 2 elements for the reason and 1 for the guidance, and none was hittable. `p10` and `p11` step 1 timed out without identifying `menu`. The deleted frame check would also have failed this build. An earlier attempt moved the cells but left an onscreen button with the same label, which both the flows and the deleted frame check accept.
- [x] The seven kept tests pass on the simulator. At `534a04f5` they ran through `xcodebuild test-without-building` with `-only-testing:SuwopVRTUI/ImmichVisibilityUITests` and `-only-testing:SuwopVRTUI/ImmichVisibilityStackUITests`, 7 of 7 in 239 s, including the three test files `534a04f5` edits. The review fixes edit no Swift test.
- [ ] Hosted: every Flow shard stays under 15 minutes with the new paths, `Flow head merge` and the `VRT gate` pass, and the UI lanes no longer run the seven tests.

## PR 18. Immich archive and locked photos as flows

Five flows replace six XCUITests. Each context is isolated and pins `{language: en, text_size: L}`, which selects `iphone-default-en` with the app still in Japanese.

- `archive-roundtrip.yaml` runs both changes from `testGalleryArchiveAndTimelineUseNoPINAndPreserveOriginalsAndBothAlbums` in one path.
- `archive-lost-reply.yaml` covers `testLostReplyIsInspectOnlyAndNeverReplaysTheMutation`.
- `archive-busy.yaml` branches from one launch fixture for `testPendingOnlyCommandDisablesTheObservedMenuActionBeforeRustIsBusy` and `testCoreHTTPWorkDisablesTheMenuActionUntilTheResponseCompletes`. Both native tests launched with the same arguments, so the flow shares one isolated context and launch state.
- `archive-live-parent.yaml` covers `testSelectedLiveParentCancelsThenRoundtripsWithoutChangingRelatedAssets` on one planned path. It cancels, closes the viewer, waits for `busy=0`, checks `attempts=0`, `writes=0` and `source=timeline`, reopens the same photo and confirms both changes. `ImmichArchivePhotoFixture.execute` already increments `confirmationRequests` when it requests a prompt. The Live Photo fixture gallery exposes that value. Launch requires zero and `gallery-after-cancel` requires one, so the retry transition can only run after cancellation. The retry checks the Archive prompt within its transition and continues through Confirm and Refresh.
- `immich-locked.yaml` covers `testActualGalleryEntryServerAuthenticationPreviewAndCloseNeverExposeOrdinaryContent`.

### Checkpoints

Wait numbers are zero-based action indices within the transition.

- For ordinary Archive and lost reply, wait 2 checks the change action's destination. Wait 5 checks Confirm's label after the enabled and hittable wait. Round trip also checks PIN, password and device-authentication absence there. The Live Photo flow checks lock disablement at wait 3 and the change label at wait 5 after separate reach polls.
- Each Live Photo prompt uses wait 7 to sample the first tree with Confirm present. It checks both disclosure sentences, Confirm's destination label, both buttons' enablement and PIN absence. The confirmation states probe both buttons' reach in their arrival `expect`. The intervening Archive retry polls for both buttons' reach at waits 8 and 9 before tapping Confirm. The migrated native helper checked reach and full button containment during presentation. The flow has no full-frame containment check.
- Round-trip wait 16 checks the observation for the current destination when the applied outcome appears, alongside the existing inspect-action and authentication forbids. Lost-reply wait 11 checks Inspect and Confirm absence when the unknown outcome appears. Wait 1 after Inspect checks the retained unknown outcome when the Archive observation appears.
- Busy wait 4 checks that the held action is disabled. Wait 3 after release checks that it is enabled again and Confirm is absent. The fixture waits cover the held work and zero writes and PUTs.
- Locked-photo waits 3, 7 and 9 from launch check privacy at the sign-in form, enablement after typing, and the ordinary preview row without app-protected content or a Live action. After Close, wait 1 checks private filenames and raster absence on the first gallery tree, even if the sheet's Close still exists. Wait 2 polls zero writes. Wait 3 forbids every `photo-` button on the first `reads=1` sample, where the native test counted tiles. The gallery snapshot also forbids private content and tiles. The reopened form checks disabled sign-in and private-content absence at wait 3.
- The ordinary archive flows wait for the gallery menu's `表示と操作` label after viewer dismissal. The three archive contexts require that label when opening Refresh. Record opening still uses the menu identifiers where the native Records helper did.

### Classification and verdicts

- Closing arrivals require the hittable gallery or busy-menu anchor and the disappearance of their previous controls. Locked photos excludes `closeImmichLocked`. Both archive record flows exclude `closeImmichArchive`. The Live Photo galleries exclude `写真を閉じる`, Confirm and Cancel. Both released busy paths wait for the menu action to disappear as part of arrival. Persistent controls prevent the expected arrival. Privacy remains a first-tree and snapshot verdict for locked photos.
- The round-trip histories classify on `タイムライン → アーカイブ` and `アーカイブ → タイムライン`. The first history excludes the return row because the second can retain the outgoing row. A stale Archive observation beside the correct Timeline observation still classifies as Timeline history. The checked wait and snapshot `expect` require the actual destination observation, and the authentication and inspect forbids are verdict checks.
- The round-trip and Live Photo confirmations classify on the destination-specific Confirm label. A stale title leaves classification intact. A duplicate opposite Confirm label prevents either confirmation from matching. The checked wait still tests the destination label and the existing disclosure or authentication checks at their respective checkpoints.
- The busy `idle` state excludes the released pending command's barrier. When both barrier nodes persist, the released pending tree classifies as `pending-ready`. Its release wait still judges enablement and Confirm absence.
- The lost-reply observation and locked listing raster exclusions distinguish `uncertain` from `inspected` and `listing` from `previewing`. The sign-in failure banner exclusion is an additional arrival requirement for `signin-again`. The migrated test checked disabled sign-in and private-content absence on reopening. A stale banner on its own was outside that verdict.

### Remaining timing and reach differences

- The Live Photo menu reach waits poll in place. Native `reveal` used up to four swipes in each direction and asserted full containment in the app frame. Native `openChange` could retry opening the prompt once after a swallowed tap while the menu still exposed the action. The flow issues a single tap.
- Refresh waits for an enabled tree match before tapping. A late enable can pass the wait, and an absent lazy row can time out before the tap gets to scroll. Native refreshed after revealing the row and checking its enablement. Refresh and Records required full containment in the clipped menu viewport with a 12-point vertical inset. Flow reach tactics check for a hittable target.
- Ordinary Archive and lost reply require a viewer Close action. Native `closeViewer` also accepted a direct return to the gallery.
- Locked sign-in checks enablement after typing and before the tap's reach tactics. Native `submit` checked enablement after up to five upward swipes to reach the button.
- Busy taps through the runner and dismisses with `back`, which can tap the first hittable navigation-bar button or drag from 12% to 90% of the screen height. Native tapped the disabled action at its center and dismissed at normalized coordinates (0.1, 0.1). The runner's `back` can dismiss an unintended prompt before the later no-Confirm check.
- The runner allows 60 seconds for launch arrival, 15 seconds for steps and subsequent arrivals, and 10 seconds for an element lookup before the reach tactics. Native used a 5-second menu-presentation wait, 10-second polls for controls and counters, and immediate assertions after the corresponding poll or reveal.

### Native coverage and evidence

- Six tests stay native. The Live Photo parent and ordinary video AX3 tests keep their own disclosure and button geometry. The two archive history recovery tests keep viewport containment and three ownership rounds that share the same fixture counters. The locked-photo background test uses the Home button. The wrong-PIN test reads cleared placeholders from live elements, which the snapshot tree cannot expose.
- The planner reports 102 English arrivals across five shards (20, 20, 20, 21, 21), 55 default Japanese arrivals across three (18, 19, 18), and 20 AX3 Japanese arrivals in one shard. The PR 15 model puts the largest shard at 709.2 s.
- [ ] TODO(evidence) Refresh clean simulator captures for all three profiles and run `verify --settled` against the revised plan. Historical `ff03d569` captures passed 104/104 English, 55/55 default Japanese and 20/20 AX3 Japanese arrivals.
- [ ] TODO(evidence) Refresh mutation captures and verify the revised checkpoints and state verdicts by path and step. Historical `ff03d569` captures failed all 25 checked waits of that plan across two builds. Record transient wait trees and the later snapshots, plus stale-tree classification controls.
- [ ] TODO(evidence) Run the six retained native tests against the new products, including the Live Photo AX3 test with the updated fixture telemetry. The six passed together in 109 seconds on `ff03d569` products.
- [ ] TODO(evidence) Confirm hosted Flow shard wall times under 15 minutes, `Flow head merge` and `VRT gate`. Confirm the UI lanes drop all six migrated tests.
