# flowreview delivery plan

This plan builds flowreview as described in [design.md](design.md). Each pull request is one change with its own evidence. Check a box only when you can point at the evidence.

## Landing order and dependencies

| PR | Branch | Depends on | May touch |
| --- | --- | --- | --- |
| 1. Spec and plan | `claude/flowreview-spec` | main | `tools/flowreview/**`, `VRT/Flows/**`, `Makefile` |
| 2. ACP captions | `codex/flowreview-acp` | The scaffold commit of PR 1 | `tools/flowreview/src/{acp,caption,sha256}.rs`, `tools/flowreview/tests/acp*`, `tools/flowreview/Cargo.toml` |
| 3. Runner and trace capture | `claude/flowreview-runner` | PR 1 | `tools/flowreview/runner/**`, `tools/flowreview/src/{classify,trace}.rs`, `scripts/vrt/**`, `Makefile` |
| 4. Review page | `claude/flowreview-review` | PR 1, and PR 2 for captions | `tools/flowreview/src/{graph,diff,layout,render}.rs`, `tools/flowreview/viewer/**` |
| 5. CI and pilot removal | `claude/flowreview-ci` | PR 3, PR 4 | `.github/workflows/**`, `experiments/video-flow/**` |

PR 2 and PR 1 run in parallel. PR 3 and PR 4 run in parallel after PR 1, because PR 1 defines the trace types.

## PR 1. Spec and plan

- [ ] Depends on: main.
- [ ] Builds: the typed model and its YAML parser, `flowreview check`, `flowreview plan`, and the trace types from the design's data shapes.
- [ ] Builds: suwop flow files in `VRT/Flows/` for the video lock flow, split into `library` and `immich-pin`, with the back transitions that the pilot could not express.
- [ ] Builds: `make flowreview-check`, which runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` for `tools/flowreview`, and runs as part of `make check`.
- [ ] Result: `flowreview check VRT/Flows` exits 0. A file with a misspelled key or a dangling `to` exits 1 with the file, the line, and the column.
- [ ] Verification, unit: parser tests for every action form, for `9:41`, `no`, and `135790` as strings, and for each validation error. Plan tests assert that every transition appears in exactly one path end and that no path is a prefix of another.
- [ ] Verification, live: `flowreview plan VRT/Flows --context immich-pin --profile iphone-ax3-ja` prints a plan that covers every `immich-pin` transition.

## PR 2. ACP captions

- [ ] Depends on: the scaffold commit of PR 1.
- [ ] Builds: the SHA-256 module, the ACP client, the caption prompt and answer parser, the caption cache, and `flowreview caption-pair --base <png> --head <png> --context <text> --agent <command>`.
- [ ] Result: the command prints a caption JSON for a pair of screenshots.
- [ ] Verification, unit: SHA-256 against the NIST vectors. The ACP client against a fake agent process that answers `initialize`, `session/new`, and `session/prompt`, asks for one permission, and streams the answer in two chunks. The parser accepts a fenced JSON answer and rejects a missing `summary`.
- [ ] Verification, live: with `npx -y @agentclientprotocol/claude-agent-acp`, a pair with a changed title gets a caption that names the title. An identical pair gets `impact: none`.

## PR 3. Runner and trace capture

- [ ] Depends on: PR 1.
- [ ] Builds: `runner/FlowReviewRunner.swift`, the classifier, and a suwop capture script that builds one revision, installs head's UI tests, runs the plan, and writes the trace.
- [ ] Result: a trace directory with one arrival per planned step.
- [ ] Verification, unit: classifier tests for known, unknown, and ambiguous arrivals.
- [ ] Verification, live: on the iOS Simulator from `VRT/environment.json`, every `immich-pin` and `library` path arrives. A deliberately wrong `identify` makes the step fail as the wrong state.

## PR 4. Review page

- [ ] Depends on: PR 1. Captions need PR 2.
- [ ] Builds: the graph and status computation, the tree diff, the layout, the HTML page, and `flowreview review`.
- [ ] Result: one HTML file with the context map, each context graph with back edges, and the detail panel.
- [ ] Verification, unit: tree-diff tests for a changed label and for identical trees. Layout tests for a back edge and a branch.
- [ ] Verification, live: a review of a base and a head that differ in one label marks that state as changed and lists the label change. A review of two identical traces marks everything as same. Screenshots of the page at desktop and portrait widths.

## PR 5. CI and pilot removal

- [ ] Depends on: PR 3 and PR 4.
- [ ] Builds: a workflow that captures base and head with flowreview and uploads the review. Deletes `experiments/video-flow` and `.github/workflows/video-flow-review.yml`.
- [ ] Verification, live: one workflow run on a pull request produces the review artifact.
