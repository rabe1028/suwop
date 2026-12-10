# flowreview design

flowreview reviews how an app's screens connect. You declare the screen-transition graph in YAML files. A generic XCUITest runner walks every declared transition on two app revisions. flowreview compares the two runs and writes one HTML review with the graph, the screenshots, the accessibility-tree differences, and optional captions that a local agent writes.

flowreview replaces `experiments/video-flow`. That pilot measured one hard-coded scenario, drew a straight line of screens, and compared screenshots by their bytes.

## Goals

- Declare any number of flows, with branches and back navigation, split into contexts such as sign-in, everyday use, and settings.
- Keep app-specific values out of the tool. Flow files hold app-specific data. Profiles hold device-specific data.
- Decide every status with a deterministic comparison. Agent captions explain a difference. They never decide one.
- Prepare for automatic exploration, which later compares an observed graph with the declared graph.

## Pipeline

```
flows/*.yaml ──check──▶ Spec
Spec + context + profile ──plan──▶ plan.json
plan.json ──FlowReviewRunner (XCUITest, once per revision)──▶ trace directory
Spec + base trace + head trace ──review──▶ review.html
Spec + base trace + head trace ──caption (ACP agent)──▶ captions.json ──review──▶ review.html
```

| Command | Input | Output |
| --- | --- | --- |
| `flowreview check <flows>` | Flow directory | Errors with file, line, and column. Exit code 1 on any error. |
| `flowreview plan <flows> --context <id> --profile <id>` | Flow directory | `plan.json` on standard output |
| `flowreview review <flows> --base <trace> --head <trace> --out <html>` | Two trace directories | One self-contained HTML file |
| `flowreview caption <flows> --base <trace> --head <trace> --agent <command>` | Two trace directories | `captions.json` next to the head trace |

The app owns the build and the `xcodebuild` call, because both depend on the app's project. flowreview owns the plan, the runner source, and everything after the trace.

## Flow files

A flow directory holds one YAML file per context and one `profiles.yaml`.

```
VRT/Flows/
	profiles.yaml
	library.yaml
	immich-pin.yaml
```

A context file declares states, transitions between them, and entries into the context.

```yaml
context: immich-pin
title: Immich PIN sign-in and lock change
language: ja
entries:
  credentials: {via: library/menu}
  confirmation: {launch: [--immich-visibility-fixture, --start-at-lock-confirmation]}
states:
  credentials:
    title: PIN sign-in
    identify:
      all: [{id: immichLockedEmail}, {id: immichLockedPIN}]
  confirmation:
    title: Lock confirmation
    identify:
      all: [{id: cancelImmichVisibility, hittable: true}]
    expect:
      - {id: immichVisibilityConfirmationTitle, label: ロックへ変更しますか？}
transitions:
  - from: credentials
    to: confirmation
    name: Sign in
    do:
      - {type: immichLockedEmail, text: fixture@example.invalid}
      - {type: immichLockedPIN, text: 135790, secure: true}
      - {tap: openImmichLocked}
  - {from: credentials, to: library/viewer, name: Cancel sign-in, do: [{tap: closeImmichLocked}]}
```

flowreview reads YAML 1.2. A plain `9:41`, `no`, or `135790` stays a string wherever the format expects a string. Unknown keys are errors.

### States

A state has two predicates over the accessibility tree.

- `identify` says that the screen is this state. It uses the fewest elements that stay the same across revisions. flowreview pairs base and head states with it, so a change in `identify` reads as a different screen.
- `expect` says what the screen must show. A change in an `expect` value is a reported difference. An `expect` that fails is a failed check.

`identify` takes `all`, `any`, and `none` lists. At least one list is non-empty. A matcher selects elements by `id`, `role`, `label`, and `value`, and filters them by `enabled` and `hittable`. A matcher names at least one of `id`, `role`, or `label`. Prefer `id`, because `label` depends on the language. A file that uses `label` declares that language with `language`.

### Transitions and actions

A transition has `from`, `to`, `name`, and `do`. The key of a transition is `(from, name, to)`, so two transitions between the same states need different names. `to` may name a state in another context as `context/state`.

An action says what to do, never how to reach the element:

| Action | Meaning |
| --- | --- |
| `{tap: X}` | Tap the element that matches `X`. |
| `{type: X, text: T, secure: true}` | Focus `X` and type `T`. `secure` hides `T` in the review. |
| `{swipe: up}` or `{swipe: up, on: X}` | Swipe in a direction, on the window or on `X`. |
| `{back: true}` | Leave the screen the way a person would: the navigation back button, or a sheet dismissal. |
| `{wait: X}` or `{wait: X, present: false}` | Wait until `X` exists, or until it is gone. |

`X` is a string, which means `{id: X}`, or a matcher map.

### Entries

An entry says how a run reaches a state from outside the context. `launch` starts the app with arguments that open the state directly. `via` names a state in another context and reaches it through that context's transitions. A context has at least one entry.

### Conditional parts

`only` and `except` on a state or a transition limit it to profiles with given traits, such as `{platform: macos}`. Use them only when the structure differs. A presentation difference, such as a full-screen cover on iOS and a sheet on macOS, keeps one transition. `flowreview check` counts conditional parts, so their growth stays visible.

## Device-dependent and device-independent parts

| Layer | Holds | Depends on the device | Place |
| --- | --- | --- | --- |
| Graph | Contexts, states, transitions, `identify`, `expect` | No. A `label` depends on the language. | Context files |
| Profile | Platform, language, region, text size, appearance, status-bar time, launch arguments | Yes | `profiles.yaml` |
| Reach | Scrolling, native-menu paging, keyboard avoidance | Yes | The runner |

```yaml
toolchain: ../environment.json
profiles:
  iphone-ax3-ja: {platform: ios, language: ja, region: JP, text_size: AX3, launch: [--large-text], status_bar_time: 9:41}
```

The toolchain file is JSON with `xcode`, `runtime`, and `device`. flowreview ignores its other keys, so suwop points at `VRT/environment.json`. A run is one context on one profile. flowreview compares base and head only on the same profile. A profile's `launch` arguments follow the entry's arguments, because the text-size switch is app-specific.

When `X` exists but is not hittable, the runner tries each reach tactic in order: scroll the enclosing scroll view, page a native menu, and swipe up a bounded number of times. The trace records the tactic that worked.

## Plan generation

`flowreview plan` covers every transition of the context, including transitions that leave the context. For each transition it takes the shortest path from an entry to the transition's `from` state, then the transition. It drops a path that is a prefix of another path. It orders paths by their first diverging transition, so output is stable. Each path starts from a fresh launch.

The plan carries, for each step, the actions and the `identify` of the state the step must reach. It also carries `probes`: every matcher in scope that sets `hittable`, because a tree snapshot has no hit-test result.

## Runner and trace

`runner/FlowReviewRunner.swift` is one self-contained XCUITest file. The app copies it into its UI-test target and runs `-only-testing:<UITestTarget>/FlowReviewRunner/testPlan`. `xcodebuild` passes `TEST_RUNNER_FLOWREVIEW_PLAN` and `TEST_RUNNER_FLOWREVIEW_OUT` to the runner as `FLOWREVIEW_PLAN` and `FLOWREVIEW_OUT`. The runner reads the plan path and writes the trace directory on the host.

For each path, the runner launches the app, records the arrival at the entry state, and then runs each step. A step runs its actions, waits for the target `identify` with a timeout, and records the arrival. A failed step ends its path and the runner moves to the next path.

To compare two revisions, run head's runner on both revisions. In suwop, the UI-test target imports only XCTest, Foundation, and notify, so the capture script replaces the base checkout's `VRT/UITests` with head's copy.

```
trace/
	trace.json
	shots/<path>-<step>.png
	trees/<path>-<step>.json
```

`trace.json` holds the plan digest, the provenance (app SHA, runner SHA, toolchain, profile), and one record per step: the transition key, the outcome, the reach tactics, and the arrival files. A tree file is the snapshot of the app: `role`, `id`, `label`, `value`, `enabled`, `selected`, `frame`, and `children`, plus the probe results.

## Classification and fingerprints

flowreview classifies every arrival against the `identify` of every state in scope. The result is one known state, an unknown screen, or an ambiguous match. A step passes only when the arrival classifies as its target state. The other results are findings: the wrong state, an unknown screen, or an ambiguous declaration.

A fingerprint is the sorted set of `(role, id)` pairs of the elements that have an `id`. It leaves out labels, values, and counts. flowreview stores it for each arrival, and exploration groups unknown screens by it.

## Comparison

flowreview pairs states by `context/state` and transitions by `(from, name, to)`. Each layer below runs only when the layer above found a difference.

| Layer | Input | Result | Deterministic |
| --- | --- | --- | --- |
| Bytes | PNG digests | Equal screenshots skip the rest. | Yes |
| Tree | Tree snapshots | Elements added or removed, and label, value, enabled, or frame changes | Yes |
| Caption | Two screenshots, the tree changes, the transition | A summary, a list of changes, and an impact | No |

A tree element's key is its `id`. An element without an `id` uses its role, its label, and its position among siblings with the same role and label.

A state or a transition gets one status: same, changed, only in head, only in base, unreached in head, or unreached in base. head's flow files drive both runs. A state that head's flow files removed comes from the diff of the base and head flow files and shows as removed.

## Captions over ACP

`flowreview caption` talks to an agent over the Agent Client Protocol, version 1. The agent command is local configuration. The default is `npx -y @agentclientprotocol/claude-agent-acp`, which uses the local Claude Code sign-in.

1. Spawn the agent and send `initialize` with no file-system or terminal capabilities.
2. Require `promptCapabilities.image` in the reply.
3. Send `session/new` with an empty temporary directory as `cwd` and no MCP servers.
4. Send `session/prompt` with the instructions, the context, the base screenshot, and the head screenshot as image blocks.
5. Concatenate the `agent_message_chunk` updates until the prompt result arrives. Reject every `session/request_permission`.
6. Parse the JSON answer. On a parse error, send the error back once and parse again.

```json
{"summary": "…", "changes": [{"kind": "text", "element": "…", "before": "…", "after": "…"}], "impact": "cosmetic"}
```

`impact` is `none`, `cosmetic`, `content`, or `behavior`. A caption's cache key is the SHA-256 of the prompt version, the agent command, both screenshots, and the tree changes. The review shows each caption with the agent name and its time. CI runs no captions.

## Review page

The page opens on a map of contexts. A context's node shows its difference count, and an arrow is a transition between contexts. Selecting a context opens its graph. States of other contexts appear as faded external nodes.

flowreview computes the layout itself, so tests can check it. A state's rank is its breadth-first distance from the entries. A transition to the same rank or a lower rank is a back edge and draws as an arc. Ordering inside a rank uses the average position of neighbors, repeated four times. The page draws the layout as SVG and needs no network.

The detail panel shows the base and head screenshots side by side, as an overlay with a slider, or as blinking images. It also shows the caption, the tree changes, and the check results.

## Automatic exploration (later)

An explorer starts at an entry, taps each hittable element of the current tree, and classifies the screen that appears. It groups unknown screens by fingerprint. It returns to a state by relaunching and replaying the shortest path, the same way a plan path runs. It stops at a context boundary and at limits for depth, actions, and time. The explorer writes the same trace format. flowreview then compares the observed graph with the declared graph:

| Finding | Meaning |
| --- | --- |
| Declared transition never observed | The transition is unreachable. |
| Observed transition never declared | The app has a path that the design lacks. |
| Unknown screen | The app has a screen that the design lacks. |
| `expect` mismatch | The screen content drifted. |

## Decisions

- **Rust.** suwop pins Rust 1.100.1 in `rust-toolchain.toml` and checks Rust with strict clippy and cargo-deny. OxCaml has no toolchain on the development machine or in CI. Python is what the pilot used and what this tool replaces.
- **serde-saphyr 3 for YAML.** It reads YAML 1.2, rejects unknown keys, and reports the line and column with a snippet. A throwaway comparison with yaml-rust2 0.13 showed that yaml-rust2 loses positions and needs hand-written mapping. serde-saphyr brings 24 crates with serde, against 11 for serde and serde_json alone.
- **An independent Cargo workspace.** `tools/flowreview/Cargo.toml` declares `[workspace]`, so the tool has its own lock file and moves out of suwop without edits.
- **No async runtime.** The ACP client uses `std::process` and one reader thread.
- **SHA-256 in the crate.** The tool needs digests for content addressing, not for security. A short implementation with the NIST test vectors replaces the `sha2` dependency tree.

## Data shapes

These Rust types are the contract between modules. Parse functions build them from YAML and JSON at the boundary. Code inside the crate trusts them.

```rust
pub struct ContextId(String);      // [a-z0-9-]+
pub struct StateId(String);        // [A-Za-z0-9_-]+
pub struct ProfileId(String);
pub struct StateRef { pub context: ContextId, pub state: StateId }        // "context/state"
pub struct EdgeKey { pub from: StateRef, pub name: String, pub to: StateRef }

pub struct Spec { pub contexts: BTreeMap<ContextId, Context>, pub profiles: Profiles }
pub struct Context {
	pub id: ContextId,
	pub title: String,
	pub language: Option<String>,
	pub entries: BTreeMap<StateId, Entry>,
	pub states: BTreeMap<StateId, State>,
	pub transitions: Vec<Transition>,
}
pub enum Entry { Launch(Vec<String>), Via(StateRef) }
pub struct State { pub title: String, pub identify: Identify, pub expect: Vec<Matcher>, pub condition: Condition }
pub struct Identify { pub all: Vec<Matcher>, pub any: Vec<Matcher>, pub none: Vec<Matcher> }
pub struct Matcher {
	pub id: Option<String>,
	pub role: Option<Role>,
	pub label: Option<String>,
	pub value: Option<String>,
	pub enabled: Option<bool>,
	pub hittable: Option<bool>,
}
pub struct Transition { pub key: EdgeKey, pub actions: Vec<Action>, pub condition: Condition }
pub enum Action {
	Tap(Matcher),
	Type { target: Matcher, text: String, secure: bool },
	Swipe { direction: Direction, on: Option<Matcher> },
	Back,
	Wait { target: Matcher, present: bool },
}

pub struct Plan { pub spec_digest: Digest, pub context: ContextId, pub profile: Profile, pub probes: Vec<Matcher>, pub paths: Vec<PlannedPath> }
pub struct PlannedPath { pub id: String, pub entry: StateRef, pub launch: Vec<String>, pub steps: Vec<PlannedStep> }
pub struct PlannedStep { pub edge: EdgeKey, pub actions: Vec<Action>, pub arrive: Identify }

pub struct Element { pub role: Role, pub id: Option<String>, pub label: String, pub value: Option<String>, pub enabled: bool, pub selected: bool, pub frame: Rect, pub children: Vec<Element> }
pub enum Classification { Known(StateRef), Unknown(Fingerprint), Ambiguous(Vec<StateRef>) }
pub enum StepOutcome { Arrived, TimedOut, ActionFailed(String), NotRun }
```
