# flowreview design

flowreview reviews how an app's screens connect. You declare the screen-transition graph in YAML files. A generic XCUITest runner walks every declared transition on two app revisions for each profile. flowreview compares the runs by profile and writes one HTML review with the graphs, the screenshots, the accessibility-tree differences, and optional captions that a local agent writes.

flowreview replaced the `experiments/video-flow` pilot, which measured one hard-coded scenario, drew a straight line of screens, and could say that a screenshot changed but not what changed on the screen.

## Goals

- Declare any number of flows, with branches and back navigation, split into contexts such as sign-in, everyday use, and settings.
- Keep app-specific values out of the tool. Flow files hold app-specific data. Profiles hold device-specific data.
- Decide every status with a deterministic comparison. Agent captions explain a difference. They never decide one.
- Prepare for automatic exploration, which later compares an observed graph with the declared graph.

## Pipeline

```
flows/*.yaml ──check──▶ Spec
Spec + profile (+ context) ──plan──▶ plan.json
plan.json ──FlowReviewRunner (XCUITest, once per revision)──▶ trace directory
Spec + base/head trace pairs ──review──▶ index.html + shots/
Spec + base/head trace pairs ──caption (ACP agent)──▶ caption cache ──review──▶ index.html + shots/
```

| Command | Input | Output |
| --- | --- | --- |
| `flowreview check <flows>` | Flow directory | Errors with file, line, and column. Exit code 1 on any error. |
| `flowreview profiles <flows>` | Flow directory | One profile id per line, in id order |
| `flowreview plan <flows> [--context <id>] --profile <id>` | Flow directory | `plan.json` on standard output |
| `flowreview verify <flows> --trace <dir> [--settled]` | Flow directory and one trace directory | One line per arrival. Exit code 1 when an arrival fails to reach its state, a state or wait check fails, the trace is invalid, or, with `--settled`, a screenshot fails to settle. |
| `flowreview review <flows> --base <trace>... --head <trace>... --out <dir> [--base-flows <dir>] [--captions <dir>]` | One base and head trace directory per profile | Offline review directory with index.html and its screenshots |
| `flowreview caption <flows> --base <trace>... --head <trace>... --cache <dir> [--agent <command>] [--agent-meta <json>]` | One base and head trace directory per profile | One cache for captions across all supplied profiles |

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

flowreview reads YAML 1.2. A plain `9:41`, `no`, or `135790` stays a string wherever the format expects a string. Unknown keys are errors. [flow-format.md](flow-format.md) lists every key, every check, and the plan JSON.

### States

A state has two predicates over the accessibility tree.

- `identify` says that the screen is this state. It uses the fewest elements that stay the same across revisions. flowreview uses it to classify each captured screen, independently of how arrivals are paired for comparison.
- `expect` says what the screen must show. A change in an `expect` value is a reported difference. An `expect` that fails is a failed check.

`identify` takes `all`, `any`, and `none` lists. At least one list is non-empty. A matcher selects elements by `id`, `role`, `label`, and `value`, and filters them by `enabled`, `hittable`, and `selected`. An `id`, `label`, or `value` can match exact text, a substring with `contains`, or the start of the string with `prefix`. Each comparison uses nonempty, case-sensitive, literal text. A matcher names at least one of `id`, `role`, or `label`. Prefer `id`, because `label` depends on the language. A file that uses `label` declares that language with `language`.

### Transitions and actions

A transition has `from`, `to`, `name`, and `do`. The key of a transition is `(from, name, to)`, so two transitions between the same states need different names. `from` names a state of the file's own context. `to` may name a state in another context as `context/state`.

An action says what to do, never how to reach the element:

| Action | Meaning |
| --- | --- |
| `{tap: X}` | Tap the element that matches `X`. |
| `{type: X, text: T, secure: true}` | Focus `X` and type `T`. `secure` marks `T` as a secret but changes no behavior. |
| `{swipe: up}` or `{swipe: up, on: X}` | Swipe in a direction, on the window or on `X`. |
| `{back: true}` | Leave the screen the way a person would: the navigation back button, or a sheet dismissal. |
| `{wait: X}` or `{wait: X, present: false}` | Wait until `X` exists, or until it is gone. |

`X` is a string, which means `{id: X}`, or a matcher map.

A wait action can require elements with `expect` and forbid elements with `forbid`. In a transition with several waits, this attaches each assertion to the first sample at which its own target is present or absent. The check lists default to empty and accept tree matchers without `hittable`.

flowreview never copies the action's `text` into the review page or the caption prompt. What a field displays is captured in its screenshot and accessibility tree. Both outputs can show that content in screenshots and tree changes. iOS displays a secure text field's contents as dots, but setting `secure: true` on an action does not make a normal text field secure. The plan and XCTest's log still hold the typed text.

### Entries

An entry says how a run reaches a state from outside the context. `launch` starts the app with arguments that open the state directly. `via` names a state in another context and reaches it through that context's transitions. The other context declares the transition from that state to the entry. A context has at least one entry.

### Conditional parts

`only` and `except` on a state or a transition limit it to profiles with given traits, such as `{platform: macos}`. `only` keeps the part for a profile that has every listed trait, and `except` leaves it out for such a profile. Use them only when the structure differs. A presentation difference, such as a full-screen cover on iOS and a sheet on macOS, keeps one transition. `flowreview check` counts conditional parts, so their growth stays visible.

## Device-dependent and device-independent parts

| Layer | Holds | Depends on the device | Place |
| --- | --- | --- | --- |
| Graph | Contexts, states, transitions, `identify`, `expect` | No. A `label` depends on the language. | Context files |
| Profile | Platform, launch language and region, app label language, text size, appearance, status-bar time, launch arguments, screenshot mask and review tolerance | Yes | `profiles.yaml` |
| Reach | Scrolling, native-menu paging, keyboard avoidance | Yes | The runner |

```yaml
toolchain: ../environment.json
profiles:
  iphone-ax3-ja:
    {platform: ios, language: ja, region: JP, text_size: AX3, launch: [--large-text], status_bar_time: 9:41,
     mask: [{x: 380, y: 2576, width: 446, height: 30}], tolerance: 2}
  iphone-default-ja:
    {platform: ios, language: ja, region: JP, text_size: L, status_bar_time: 9:41,
     mask: [{x: 380, y: 2576, width: 446, height: 30}], tolerance: 2}
  iphone-default-en:
    {platform: ios, language: en, region: US, app_language: ja, text_size: L, status_bar_time: 9:41,
     mask: [{x: 380, y: 2576, width: 446, height: 30}], tolerance: 2}
```

The capture launches the app with the profile's `language` and `region` as its preferred language and region. Source captures use Xcode's test language and region flags, and captures from shared products set `TestLanguage` and `TestRegion` in the prepared xctestrun. `only` and `except` match that `language`. The simulator's own system UI keeps the simulator's language. The optional `app_language` defaults to `language` and tells the planner which language the app's labels use. Suwop declares only Japanese in `CFBundleLocalizations`, so on `iphone-default-en` its labels remain Japanese, and the US region shows the viewer's time as 午前9:00 where Japan shows 9:00.

The toolchain file is JSON with `xcode`, `runtime`, and `device`. flowreview ignores its other keys, so suwop points at `VRT/environment.json`. A run is one profile, on every context or on one. flowreview compares base and head only on the same profile. A profile's `launch` arguments follow the entry's arguments, because the text-size switch is app-specific. A profile's `mask` lists screenshot rectangles, in pixels, that the runner paints gray before it compares or saves a screenshot. The simulator shows the home indicator after a launch and hides it a moment later, so one of six captures of the same app saved it on three screens that the other five saved without it. The status bar has `simctl status_bar`; the home indicator has no such switch, so suwop masks its strip.

A profile's `tolerance` is the maximum allowed difference per pixel channel in review, from 0 to 255, with 0 as the default. The first hosted run flagged an unchanged library screen because the Liquid Glass edges of the toolbar and tab bar had two stable renderings that differed at 399 of 3,162,132 pixels. Local captures reproduced the two renderings after launch and after returning from the viewer, with a maximum channel difference of 2 out of 255, so suwop uses 2.

When `X` exists but is not hittable, the runner tries each reach tactic in order: scroll the enclosing scroll view, page a native menu, and swipe up a bounded number of times. The trace records the tactic that worked.

## Plan generation

`flowreview plan` covers every transition that the profile keeps in every context, or in the one context that `--context` names, including transitions that leave a context. One plan for every context lets one capture and one review show the whole app. For each transition it takes the shortest path from an entry of the transition's context to its `from` state, then the transition. A `via` entry walks the other context's transitions to the `via` state, then takes the transition from that state to the entry. It drops a path that is a prefix of another path, also when the longer path belongs to another context. It orders paths by their first diverging transition, with transitions ordered by context id and then by their order in the file, so output is stable. Path ids are `p01`, `p02`, and so on, in that order. Each path starts from a fresh launch with the entry's arguments followed by the profile's.

The plan carries the `identify` and any `forbid` matchers of each path's entry state and each step's target state, along with the step's actions. It omits empty state `forbid` lists and empty wait check lists, preserving the plan bytes and digest for existing plans. It also carries every distinct `hittable` matcher from the `identify` or `expect` of a state that the profile keeps in any context. These probes record hit-test results, which a tree snapshot lacks. Probes preserve the string operators and selection flag. The plan also carries the profile and the toolchain, so a capture script reads one file.

The plan has no spec digest. The trace records the SHA-256 of the plan file instead, and that digest covers the planned flows, contexts, and capture settings. The plan omits `app_language` and the review-only `tolerance`, so neither changes the plan bytes or digest. The runner's exact settle check is unchanged.

`isolated` and the derived launch sets live in the spec. The runner waits on the planned target's `identify`. Suwop's capture records a digest of the flows in the trace's `runner_sha`, which review and caption compare across each pair. Classification reads the spec, and the plan digest covers the capture instructions.

`flowreview check` plans every context on every profile. An unreachable transition, a `via` entry without its transition, a `via` cycle, and a context on a path whose `language` differs from the profile's `app_language` are errors before any simulator runs.

## Runner and trace

`runner/FlowReviewRunner.swift` is one self-contained XCUITest file. Suwop's UI-test target includes it directly from that path. The UI shards leave it in the registered inventory but exclude it from their test selection and required coverage. A flow capture runs `-only-testing:<UITestTarget>/FlowReviewRunner/testPlan`. `xcodebuild` passes `TEST_RUNNER_FLOWREVIEW_PLAN` and `TEST_RUNNER_FLOWREVIEW_OUT` to the runner as `FLOWREVIEW_PLAN` and `FLOWREVIEW_OUT`. The runner reads the plan path and writes the trace directory on the host.

For each path, the runner launches the app, records the arrival at the entry state, and then runs each step. A step runs its actions, waits for the target `identify` with a timeout, and records the arrival. When the target is reached, the runner gives the accessibility tree up to 3 seconds to stop changing. For each snapshot it also looks for two equal screenshots in a row for up to 3 seconds, because the review compares screenshot bytes and a transition can still be animating, such as the status bar after a full-screen cover closes. If no pair matches, the runner saves the last screenshot and writes `"settled": false` in the snapshot. A failed action or arrival timeout ends its path and the runner moves to the next path.

At launch and after a step, the runner checks `forbid` on the tree where `identify` first holds, each tree sampled while settling, the snapshot tree, and any app snapshot a probe takes while the snapshot's probes are recorded. The first match supplies the `forbidden_tree` artifact. The normal snapshot and the rest of the path still run. The tree alone decides each forbidden matcher.

During a step, a wait with checks polls the accessibility tree and saves the first successful snapshot that satisfies the target and `present` value. The target and both check lists use tree matchers. The runner saves the sample for every completed checked wait and continues to the next action. Verify and review evaluate both check lists on that sample, before considering the later arrival snapshot.

- `TEST_RUNNER_FLOWREVIEW_APP_SHA` and `TEST_RUNNER_FLOWREVIEW_RUNNER_SHA` carry the provenance. Without the plan and output variables, `testPlan` is skipped, so the copied file does nothing in an ordinary test run.
- The runner evaluates `identify` on the app's tree snapshot with the classifier's rules, and evaluates `hittable` with element queries on the device. It waits 60 seconds for the launch arrival and 15 seconds for a step arrival. When the `identify` holds, it waits up to 3 seconds for two equal trees in a row, then takes the snapshot.
- Action target lookup requires an existing element that matches every specified field, including `hittable`. Actions and probes share the same device query, including waits without checks. A matcher with only exact text and no `value` becomes one predicate: `==` on the identifier and label, and `== YES` or `== NO` on `enabled` and `isSelected`. For a matcher with `contains`, `prefix` or `value`, the runner takes one snapshot of the app, finds the elements that the tree's comparison matches, and queries the device for the actual identifier, label or value of each, with `==`, on only the fields that the matcher names. The runner never uses `CONTAINS` or `BEGINSWITH`. They treat canonically equivalent text as equal, which both admits and drops elements that the literal comparison decides the other way, and they raise on a numeric value. For taps and typing, the runner waits up to 10 seconds for a match and tries reach tactics when it still needs a hittable target. It does not try to make an explicitly non-hittable target hittable. An XCTest failure inside an action, such as a tap on a missing element, becomes the step's `action_failed` message. The runner test itself fails only when it cannot read the plan or write the trace, so a capture script can tell a broken capture from a failing app.
- `scroll` drags the nearest scrolling ancestor of the target inside the part of it that its ancestors leave visible above the keyboard and its input bar. `menu_page` drags the frontmost collection view outside the keyboard, starting on an enabled button row, and allows two pans that move nothing. A native menu at a large text size creates a cell only when it scrolls into view, so while the target is not in the tree, `menu_page` pages by half the menu's height, down first and then up, until the target appears. `swipe_up` swipes the window up to four times.

To compare two revisions, run head's runner on both revisions. Suwop's UI tests don't import the app module, so the base build and capture both temporarily replace the base checkout's `VRT/UITests` with head's copy.

In suwop, `make flowreview-capture PROFILE=<id> OUT=<empty dir>` captures every context of head, and `CONTEXT=<id>` captures one. With no `PROFILE`, it captures each id from `flowreview profiles` in its own `OUT/<profile>` directory. `CHECKOUT=<dir>` captures another checkout with head's flows, UI tests, and runner, and `FLOWS=<dir>` reads another flow directory. The script plans the run, refuses a toolchain that differs from `VRT/environment.json`, and uses the simulator, Xcode check, and `DerivedData/VRT.lock` of `make vrt`. It applies the profile's language, region, appearance, and status-bar time, and runs only `FlowReviewRunner/testPlan`. With `SUWOP_SIMULATOR_PRODUCTS`, capture checks the manifest against the captured checkout, including the installed tests on base. The producer records this identity before the build and verifies it again when staging the products. Capture prepares a separate xctestrun next to the products and runs `test-without-building`. The prepared run uses the profile's language and region in both the test settings and the test and app launch arguments. Without staged products, capture builds from source. Cleanup restores the checkout and appearance, clears any status-bar override it set, and shuts down the simulator.

Head never copies the runner, and the UI-test target excludes a `VRT/UITests/FlowReviewRunner.swift` that an older capture left behind. A change to the runner runs CI's app jobs, because the UI-test target compiles it. Base gets head's runner at `tools/flowreview/runner/FlowReviewRunner.swift` if base's project already lists that path, or temporarily under `VRT/UITests` otherwise. Before taking either lock, base capture refuses uncommitted changes or ignored files where it installs the tests or runner. Ignored files elsewhere, such as `DerivedData`, don't count. The capture defers `SIGHUP`, `SIGINT`, and `SIGTERM` until it can track the current change and restore it during cleanup. If `SIGKILL` skips cleanup, it can leave a stale `VRT.lock`, the original UI-test directory saved as `base-UITests`, and, when replaced separately, the original runner saved as `base-FlowReviewRunner.swift`. Both backups are in the base checkout's capture logs under `DerivedData/FlowReviewArtifacts`.

In `.github/workflows/ci.yml`, each `Flow <profile> <shard>/<count>` job runs beside the iOS UI lanes on `xcode-27` and captures head from the products that `iOS test build` already built. `VRT/flow-shards.json` gives each profile's count. The build and base planner expand the same file into matrix rows, and the VRT gate reads it for the expected job names. This keeps one count per profile and removes the need to parse the workflow.

[Apple CI selection](../../../docs/ci-efficiency.md#choosing-the-apple-checks) chooses a single Japanese standard-size plan for ordinary PRs and all profiles for sensitive changes and manual runs. The VRT gate requires the selected Flow checks and all Simulator lanes. Linux checks every definition and shard split on every run. A main push can reuse verified PR checks for the same Git tree. Only full main runs save settled head traces as base. Same-repository app PRs with `[flow-compare]` in the description plan and review base and capture it on a cache miss.

Planning weighs each path by its launch arrival plus its step arrivals. It assigns the longest paths first to the shard with the fewest assigned arrivals, breaking ties by plan order and shard number. `iOS test build` packs one full plan per profile and each shard's path IDs with the shared test products. For requested comparisons it also uploads the same files separately so base shards can download the plans by artifact ID. Both captures use the matrix from that build and check both files against the key in the matrix row, which includes the head checkout and Flow inputs, profile, shard index and count. The base shard checks out the base revision under ignored `DerivedData/FlowBase` to preserve that head fingerprint. The runner executes the selected IDs in plan order and uses the full version 1 plan to compute the trace digest. Local capture can build the same plan and path selection on demand.

`make check` limits each capture shard to 60 planned arrivals. The basic plan has 59 arrivals. The full CI matrix assigns 24 to Japanese AX3, 58 and 59 to English, and 55 to Japanese. [PR run 49490965499](https://github.com/rabe1028/suwop/actions/runs/49490965499) spent 673 seconds outside the capture step across 14 head and base jobs. The slowest capture per arrival cost 523 seconds for 29 arrivals. Allowing 20 seconds per arrival and 180 seconds for setup and teardown gives 1,380 seconds at the cap, leaving 120 seconds in a 25-minute job. The workflow test limits each revision to four capture jobs and 100 total timeout minutes. Measure the new splits on hosted runners before changing this budget.

Head and base capture jobs upload one artifact per shard. Linux downloads them into directories named after the artifacts and requires the exact set of names for the configured profiles and shard counts. `flowreview merge` reads the inputs in shard order, checks each shard's digest against the full plan, requires matching provenance and the exact assigned paths in plan order, and writes the whole version 1 trace in plan order. It copies each referenced screenshot and tree from the shard that recorded it. `Flow head merge` runs `flowreview verify` and publishes the whole-profile traces as `flow-head`. The VRT gate requires a successful merge and verification, a successful capture matrix, and a successful conclusion for each exact shard job in the run's latest jobs across all API pages. Downloads go under `RUNNER_TEMP` and capture output goes under ignored `DerivedData/` to preserve the shared products' checkout fingerprint. The account can run five macOS jobs at once. Merge, verification, review, and base cache work run on Linux.

On pull requests, CI treats every input in `scripts/vrt/flowreview_inputs.py` as an app change for job selection, while documentation stays independent. Manual runs always select the app jobs. The script gives the app and runner input sets separate SHA-256 digests from their Git tree entries, including uncommitted and untracked files. App inputs come from the captured checkout and include the `Makefile` used by `make simulator-products`. Runner inputs drive the capture from head and include the UI tests, flows, runner, tool, capture scripts, and pinned tool versions. A new kind of input must join the lists in the change that adds it so an old cached base cannot outlive a change to that input.

After a full head capture and merge on main, Linux's `Flow base save` downloads the merged traces and requires every profile. If `flowreview verify --settled` accepts them all and the key is not already cached, it saves the whole set under `flowreview-base-v2-<app digest>-<runner digest>`. An unsettled trace is noted in the job summary and prevents saving the set without failing the job. For an explicitly requested same-repository comparison, Linux's `Flow base plan` uses the merge commit's first parent as base. If the app digests match, it notes that the app is unchanged and requests no base jobs, even if the runner or flows changed. Otherwise it restores one set keyed by base's app digest and head's runner digest. Every trace cache save and restore uses the same relative path, `DerivedData/FlowTraces`. The planner uploads an exact hit only if all matrix profiles are present and their traces agree on `app_sha`. They may come from an earlier revision with the same inputs. On a miss, `Flow base build` checks out the first parent and builds the simulator products with head's runner and UI tests through base's `make simulator-products`. It uses the same Rust cache key and Cargo settings as `iOS test build` and moves the restored outer `target` to `base/target` before building. The standalone wrapper forwards cancellation to the build process group before restoring the checkout and shields restoration from `SIGHUP`, `SIGINT`, and `SIGTERM`. The job publishes one tarball named for the run and attempt. The base products and the separate head plans are kept for 14 days, as long as the review inputs they feed, so a shard-only rerun works until the whole run's review artifacts expire. Each `Flow base <profile> <shard>/<count>` job downloads both producer artifacts by ID and captures using head's plan, runner, and split. If the base products download fails, the shard tells the operator to rerun `Flow base build` and its dependents, or every job once the run is 14 days old. If no base shard uploads, review still runs and reports the missing pair. A failed build without products skips the base shards and takes the existing missing-base path in review. The VRT gate depends on head's jobs.

The non-gating Linux `Flow review` job merges any newly captured base shards before verifying or pairing them. It saves the whole set under the pull request's base key only if every matrix profile passes `flowreview verify --settled`. Unsettled base traces still go into the review. The job runs `flowreview review` once when every profile has a base and head trace. It reads base's flows when they pass `flowreview check`, so states and transitions removed by the pull request show as removed. The `flow-review` artifact contains the page and paired traces for local captioning. When the app is unchanged it contains only the head traces, and the job summary says why. In both modes the summary names every matrix profile without a head trace. Fork pull requests get the head shards and merge alongside the iOS UI lanes.

`flowreview review --pages <dir>` also writes one self-contained page per profile. A separate Linux job publishes each page to GitHub Pull Request Artifacts, so reviewers open the comparison inside the pull request without downloading the Actions artifact. Viewers must enable Feature preview > Pull Request Artifacts. The full-resolution `flow-review` Actions artifact stays. The page embeds each screenshot once as a JPEG data URI, because a PR artifact body is capped at 16 MiB and carries no attachments. Screenshots of a differing state or transition get the higher resolution, and both sides of a pair always get the same one. Review starts with those at full size and the rest at three quarters, and steps both down until the page is at most 15 MiB, which leaves room for the escaping that the API request adds. If even the smallest step is too large, it writes that page anyway and publishing fails. The viewer source sits in a `text/plain` script and a failing `<img>` event handler turns it into a real script, because GitHub does not run inline scripts but does run inline event handlers.

```
trace/
	trace.json
	shots/<path>-<step>.png
	trees/<path>-<step>.json
	trees/<path>-<step>-forbidden.json
	trees/<path>-<step>-wait<action index>.json
```

Step 0 is the arrival after launch. Step `n` is the arrival after the plan's step `n`.

`trace.json` holds the format version, the SHA-256 of the plan file, the provenance (app SHA, runner SHA, toolchain, profile id), and one record per path. A path record holds the entry, the launch arrival, and one record per planned step: the transition key, the reach tactics with the index of the action that needed each, the optional `wait_trees` object keyed by zero-based action index, and the arrival. An arrival has an outcome and, when the runner took one, a snapshot with screenshot and tree file names. A missing `settled` field in a snapshot means `true`, including in old version 1 traces. The outcome is `arrived`, `timed_out`, `action_failed` with the action index and a message, or `not_run`. The runner writes a record for every planned step, so steps after a failed action or an arrival timeout are `not_run`.

```json
{
	"version": 1,
	"plan_digest": "<sha-256 of plan.json>",
	"provenance": {"app_sha": "…", "runner_sha": "…", "toolchain": {"xcode": "27.2", "runtime": "…", "device": "…"}, "profile": "iphone-ax3-ja"},
	"paths": [{
		"id": "p01",
		"entry": "library/gallery",
		"launch": {"outcome": {"kind": "arrived"}, "snapshot": {"shot": "shots/p01-0.png", "tree": "trees/p01-0.json"}},
		"steps": [{
			"edge": {"from": "library/gallery", "name": "Open video", "to": "library/viewer"},
			"reach": [{"action": 0, "tactic": "scroll"}],
			"wait_trees": {"1": "trees/p01-1-wait1.json"},
			"arrival": {"outcome": {"kind": "action_failed", "action": 2, "message": "…"}, "snapshot": null}
		}]
	}]
}
```

A tree file holds `root`, the snapshot of the app with `role`, `id`, `label`, `value`, `enabled`, `selected`, `frame` (`x`, `y`, `width`, `height`), and `children`. In the arrival snapshot tree, `probes` holds one result per plan probe: the matcher, `matched`, the number of elements that match it without `hittable`, and `hittable`, the number of those that are hittable. A probe with `hittable: true` holds when `hittable` is above 0, and a probe with `hittable: false` holds when `matched` is above `hittable`. The optional `forbidden_tree` arrival field names a tree with an empty `probes` list. Each checked-wait tree holds only `root`.

## Classification and fingerprints

`ClassificationScope` is the sorted set of state references eligible to identify an arrival. `PathClassificationScopes` holds two scopes computed once per planned path. The profile-wide scope contains every state the trace's profile keeps. The launch-set scope contains all those states in non-isolated contexts and the states in isolated contexts whose launch sets include the path's original launch arguments. The classifier removes the profile's argument suffix from the planned launch before testing membership.

Each arrival selects a scope from its expected state's context. The launch uses the path's entry and a step uses the transition's target. A non-isolated expected context selects the profile-wide scope, so an overlay matching an isolated error state can make that arrival ambiguous. An isolated expected context selects the launch-set scope.

The spec loader computes the launch sets once. Each context contributes its own ordered `launch` lists and inherits the sets of the contexts referenced by its `via` entries. It repeats the union until the sets stop growing. The planner starts at a launch entry, builds any `via` prefix through entries, and walks inside the current context before the final transition. The inherited sets cover the launch arguments carried by those prefixes. To keep an isolated final target eligible, the loader requires the source launch set to be a subset of the isolated target's set on a cross-context transition. It checks every declaration before profile filtering.

In review, both traces use head's spec and the same profile and launch list for each paired path. The viewer and caption selection use the resulting arrival checks.

One matching state identifies the screen. Multiple matches within the scope make the arrival ambiguous. Zero matches give an unknown screen with its fingerprint. Isolated contexts with distinct launch lists can use identical `identify` matchers. An arrival passes only when the runner reports arrival, the snapshot classifies as its target state, and all state and wait checks pass. Verify and review evaluate the matchers themselves. A wait check failure names its action index, matcher, and file. A named state forbidden tree must contain a match. A step must name exactly the completed checked waits in `wait_trees`, using the filename `trees/<path id>-<step number>-wait<action index>.json` for each. Each named wait tree must satisfy its target and `present` value. A trace that breaks these requirements is invalid.

`flowreview verify` checks one trace this way, without a base. It uses the expected state's scope for a timed-out or failed snapshot and names the state the app reached if exactly one state's `identify` matches, including an error state with no incoming transition. It reports the matching states for an ambiguous snapshot or the fingerprint for an unknown one. Both verify and the review page note a screenshot that did not settle without changing the arrival verdict. Verify's `--settled` fails such an arrival instead, which the workflow requires of a base before it saves one.

A fingerprint is the sorted set of `(role, id)` pairs of the elements that have an `id`. It leaves out labels, values, and counts. flowreview stores it for each arrival, and exploration groups unknown screens by it.

## Comparison

flowreview groups states by `context/state` and transitions by `(from, name, to)`. It compares accessibility trees whenever both arrivals reached the state, even if the PNGs match. A state gets a caption only when the page shows it as a pair that both sides reached, and that pair changed. A state shown by a position that one side never reached gets no caption, so the agent never compares a screen with a capture of the wrong state. Checks run on every arrival.

| Layer | Input | Result | Deterministic |
| --- | --- | --- | --- |
| Tree | Both tree snapshots | Added or removed elements and changes to compared fields independently of PNG equality | Yes |
| Pixels | Both PNGs and settled flags, and the profile's tolerance | A definitive pixel verdict requires both snapshots to be settled | Yes |
| Caption | Two representative screenshots, the tree changes, the transition | A summary, a list of changes, and an impact | No |

A tree element's key is its `id` when that `id` appears exactly once in each tree. Any other element, including one whose `id` is missing on one side or repeated, uses its role, its label, and its position among siblings with the same role and label, scoped to their parent. A paired element compares role, label, value, enabled, selected, and frame. XCUITest sometimes reports a tab bar button with an `id` and sometimes without one on identical pixels, so an `id` that comes and goes is not a change. It also lists the two unnamed containers of the library screen in either order on two launches of one build, so two trees that are equal once every element's children are taken as an unordered set have no changes. That comparison includes every `id` present in both trees, so two buttons that differ only by `id` and trade places do not compare equal there and go on to the field comparison, and it leaves out an `id` present on one side only. Siblings with the same role, label, shared `id`, and frame are told apart only by tree order, so two of them trading their value, enabled, or selected state is not a tree change; the screenshot comparison still reports it when the settled screenshots differ by more than the profile's `tolerance`. Keying siblings by screen position instead would pair the wrong elements whenever a resize reorders them, so a tree that has a real change still pairs siblings in tree order. The changes list role, label, value, enabled, and selected changes and added and removed elements first and frame changes last, each group in key order, because one wrapped header moves every element below it and its text change would otherwise sit among the moves.

Head's flow files drive classification on both traces of each pair. Verify and review require the trace digest and its ordered paths, entries, and transition keys to match the current plan for its profile, either for every context or for one context. Review and caption pair the repeated `--base` and `--head` directories by profile id in trace provenance. A profile must have one trace on each side, with the same plan digest because both captures run head's plan. All base traces must record one app revision and all head traces another, and every pair must cover the same contexts, so every profile on the page compares the same change over the same screens. Caption writes all profiles' changed pairs to one cache. Its key already covers the images.

Arrivals pair by plan path and step, including step 0 for a launch. A state includes all launches at that entry and all steps that target it. A transition includes all steps with its key. A position counts as reached on a side only when its snapshot classifies as the expected state, so a capture of the wrong screen stays a failed check and never enters the comparison. Every launch and step retains its own check result independently of comparison status.

For a position reached on both sides, a tree difference means changed. If the trees match but either frame didn't settle, the position is inconclusive. Otherwise equal PNG digests mean same. Different digests mean changed when tolerance is zero. With a positive tolerance, review reads both PNG headers and counts the pair as same only when both have the same width, height, and color type, both have 8-bit depth, and no sample differs by more than the tolerance. It decodes samples only after the headers match. A PNG must start with its only `IHDR`, and review reads chunks up to the first `IEND`, where the decoder also stops, so a chunk after the end cannot change the header that review compares. The decoder sees only the chunks that decide samples (`IHDR`, `PLTE`, `tRNS`, `IDAT`, `IEND`), because zune-png inflates `iCCP` and `zTXt` metadata without a limit: a trace with a 1 MiB `zTXt` chunk that inflates to 1 GiB peaked at 2.2 GB before this and at 51 MB after. When only one side has a `tRNS` chunk, the decoder gives that side an alpha channel that the other lacks, so review adds an opaque alpha to the other side before it compares samples. Review checks the CRC of every chunk up to `IEND`, including the ones it drops, and the zlib checksum, so a corrupted file is not compared. A decode failure names the file and stops review. A compared pair holds both images' samples in memory at once, about 2 × width × height × channels bytes: 25 MB for two 1206 × 2622 RGBA screenshots. zune-png's default limit of 16,384 pixels per side is the only bound, so replaying an untrusted trace can need several GiB.

A state or transition is unreached on a side only if no position reaches it on that side. When both sides reach it, any changed pair or any position reached on only one side makes the item changed, then any inconclusive pair makes it inconclusive, and otherwise it is same. The detail panel counts compared, changed, and one-sided positions and shows the first settled changed pair whose pixels differ, otherwise the first unsettled one, otherwise the first one-sided position, otherwise the first changed pair, otherwise the first pair, otherwise the first position. When it shows a one-sided position, it still lists the tree changes of the first changed pair and says that they come from another arrival. The panel reports matching tree fields only when it shows a pair that both sides reached, and it notes the profile's masked rectangles and any nonzero screenshot tolerance.

With `--base-flows`, a state or transition declared only by base appears as removed. A context's difference count includes each of its states and outgoing transitions whose status is other than same, including inconclusive items. States and transitions that the profile's plan does not visit are not differences.

The overview opens with the screens to review, each as a base and head pair grouped by context, except the repeats described below. Screens that look different come first. Screens with the same pixels, whose accessibility tree differs or whose frame did not settle, and planned screens that neither side reached sit in a collapsed group below, because they outnumbered the visible changes in a real comparison. A transition is listed only when no listed state already shows the same position. Previous, Next, and the left and right arrow keys step through the same list in the detail panel.

One text change can repeat on many screens. A screen whose tree changes all appear on another listed screen sits under that screen's card as one small picture with its own outlines and, if pixels changed, their share, even when it belongs to another context. An element's changed frame doesn't count, because one longer label moves its neighbors by a different amount on each screen. A screen keeps its own card when its screenshot differs in size or format, when one side didn't reach it on some path, when it has more outlined regions than that card, when only one of the two has changed pixels, or when it has no tree change besides frames.

Review outlines the changed regions. It decodes a differing pair, marks each cell of a grid 50 cells across that holds a pixel over the tolerance, joins cells up to two apart, and merges overlapping boxes. More than 12 boxes become one. The outline and the share of changed pixels are a guide and never decide a status, so a pair that cannot be decoded or that differs in size or format has no outline and is listed as looking different.

Below the screens to review, every context is a card with a thumbnail of each captured state. Cards are grouped as changed, inconclusive, same, and not captured in this profile, with the most differences first. The last group starts collapsed. Below the cards, a graph shows only the contexts that a transition connects.

A graph draws each state as its screenshot and flows left to right, wrapping after five columns, because most flows are a single chain and the longest has 14 states. A transition to the next column is a line between the two screens. Every other transition runs through a lane below its row, clear of the screens. The graph shrinks to the page width, down to about 60 percent, and then scrolls sideways or drags by its background.

When the page has multiple profiles, its header shows a switcher with the launch language, text size, and total differences for each profile. The revision line shows the current profile. The switcher keeps the current context and selection by context id, state id, or transition key. If the selected item is absent, it shows the context without the detail panel. If the context is absent, it shows the overview. A single-profile page has no switcher.

## Captions over ACP

`flowreview caption` talks to an agent over the Agent Client Protocol, version 1. The agent command is local configuration. The default is `npx -y @agentclientprotocol/claude-agent-acp@0.116.0`, which uses the local Claude Code sign-in. With neither `--agent` nor `--agent-meta`, `session/new` carries `_meta` `{"claudeCode":{"options":{"tools":[],"settingSources":[]}}}`. This disables Claude's built-in tools and excludes user, project, and local settings (including hooks from those files) from the SDK session. The adapter still resolves those settings and managed policy separately for its own decisions, such as the initial permission mode. Managed policy still applies to the SDK session, so this is not a guarantee that the prompt has no other context. Rejecting permission requests covers only the tools that ask first. Explicit `--agent-meta` replaces the default metadata, and an explicit `--agent` gets only the metadata it is given.

1. Spawn the agent and send `initialize` with no file-system or terminal capabilities.
2. Require `promptCapabilities.image` in the reply.
3. Send `session/new` with an empty temporary directory as `cwd` and no MCP servers.
4. Send `session/prompt` with the instructions, the context, the base screenshot, and the head screenshot as image blocks.
5. Concatenate the `agent_message_chunk` updates until the prompt result arrives. Reject every `session/request_permission`.
6. Parse the JSON answer. On a parse error, send the error back once and parse again.

```json
{"summary": "…", "changes": [{"kind": "text", "element": "…", "before": "…", "after": "…"}], "impact": "cosmetic"}
```

`impact` is `none`, `cosmetic`, `content`, or `behavior`. A caption's cache key is the SHA-256 of the prompt version, the agent command, the effective `_meta`, both screenshots, and the context text (screen title and id, head arrival transition or launch, and ordered tree changes). Both caption commands record the command and metadata under `agents/`, keyed by the request alone, so the review finds the most recently selected caption for that request. The review reads the cache locally and shows the command and the caption file timestamp. CI runs no captions.

## Review page

The page opens on a map of contexts. A context's node shows its difference count, and an arrow is a transition between contexts. Selecting a context opens its graph. States of other contexts appear as faded external nodes.

flowreview computes the layout itself, so tests can check it. A state's rank is its breadth-first distance from the entries. A rank is a column, and every five ranks start a new row. A transition to the same rank, a lower rank, or the next row runs through a lane below the row. Ordering inside a rank uses the average position of neighbors, repeated four times. The page draws the layout as SVG and needs no network.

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
- **serde-saphyr 3 for YAML.** It reads YAML 1.2, rejects unknown keys, and reports the line and column with a snippet. A throwaway comparison with yaml-rust2 0.13 showed that yaml-rust2 loses positions and needs hand-written mapping. With only its `deserialize` feature, serde-saphyr adds 14 crates to the 11 of serde and serde_json, 25 in all (`cargo tree -e normal --prefix none --manifest-path tools/flowreview/Cargo.toml`).
- **One raw struct per action.** An `#[serde(untagged)]` enum reports "data did not match any variant" without a position. The parser reads an action as one struct with optional keys and converts it to `Action` with an error that names the file and the transition.
- **An independent Cargo workspace.** `tools/flowreview/Cargo.toml` declares `[workspace]`, so the tool has its own lock file and moves out of suwop without edits.
- **No async runtime.** The ACP client uses `std::process` and one reader thread.
- **SHA-256 in the crate.** The tool needs digests for content addressing, not for security. A short implementation with the NIST test vectors replaces the `sha2` dependency tree.

## Data shapes

These Rust types are the contract between modules. Parse functions build them from YAML and JSON at the boundary. Code inside the crate trusts them. `Identify::new` refuses three empty lists, and `Matcher::try_from` refuses a matcher without `id`, `role`, or `label`. `StringMatcher` validates the text and map shape on input. Review pairs elements by the identifiers in their snapshots, so an ID pattern can identify a screen while the tree diff still uses each element's actual ID.

```rust
pub struct ContextId(String);      // [a-z0-9-]+
pub struct StateId(String);        // [A-Za-z0-9_-]+
pub struct ProfileId(String);      // [a-z0-9-]+
pub struct StateRef { pub context: ContextId, pub state: StateId }        // "context/state"
pub struct EdgeKey { pub from: StateRef, pub name: String, pub to: StateRef }
pub struct Position { pub line: u64, pub column: u64 }

pub(crate) type LaunchSets = BTreeMap<ContextId, BTreeSet<Vec<String>>>;
pub struct Spec {
	pub contexts: BTreeMap<ContextId, Context>,
	pub profiles: BTreeMap<ProfileId, Profile>,
	pub toolchain: Toolchain,
	pub(crate) launch_sets: LaunchSets,
}
pub struct Toolchain { pub xcode: String, pub runtime: String, pub device: String }
pub struct Profile {
	pub id: ProfileId,
	pub platform: Platform,            // ios, macos
	pub language: String,
	pub app_language: String,
	pub region: String,
	pub text_size: TextSize,           // XS … XXXL, AX1 … AX5
	pub appearance: Appearance,        // light, dark
	pub status_bar_time: Option<String>,
	pub launch: Vec<String>,
	pub mask: Vec<PixelRect>,         // x, y, width, height in screenshot pixels
	pub tolerance: u8,
}
pub struct Context {
	pub id: ContextId,
	pub file: PathBuf,
	pub title: String,
	pub language: Option<String>,
	pub isolated: bool,
	pub entries: BTreeMap<StateId, Entry>,
	pub states: BTreeMap<StateId, State>,
	pub transitions: Vec<Transition>,
}
pub struct Entry { pub route: EntryRoute, pub at: Option<Position> }
pub enum EntryRoute { Launch(Vec<String>), Via(StateRef) }
pub struct State { pub title: String, pub identify: Identify, pub expect: Vec<Matcher>, pub forbid: Vec<Matcher>, pub condition: Condition }
pub struct Identify { all: Vec<Matcher>, any: Vec<Matcher>, none: Vec<Matcher> }
pub enum StringMatcher { Exact(String), Contains { contains: String }, Prefix { prefix: String } }
pub struct Matcher {
	id: Option<StringMatcher>,
	role: Option<Role>,                // an XCUIElement.ElementType name
	label: Option<StringMatcher>,
	value: Option<StringMatcher>,
	enabled: Option<bool>,
	hittable: Option<bool>,
	selected: Option<bool>,
}
pub struct Condition { pub only: Vec<Trait>, pub except: Vec<Trait> }
pub struct Trait { pub key: TraitKey, pub value: String }       // platform, language, region, text_size, appearance
pub struct Transition { pub key: EdgeKey, pub actions: Vec<Action>, pub condition: Condition, pub at: Option<Position> }
pub enum Action {
	Tap { target: Matcher },
	Type { target: Matcher, text: String, secure: bool },
	Swipe { direction: Direction, on: Option<Matcher> },
	Back,
	Wait { target: Matcher, present: bool, forbid: Vec<Matcher>, expect: Vec<Matcher> },
}

pub struct Diagnostic { pub file: PathBuf, pub position: Option<Position>, pub problem: Problem }

pub struct Plan { pub version: u32, pub contexts: Vec<ContextId>, pub profile: Profile, pub toolchain: Toolchain, pub probes: Vec<Matcher>, pub paths: Vec<PlannedPath> }
pub struct PlannedPath { pub id: String, pub entry: StateRef, pub launch: Vec<String>, pub arrive: Identify, pub forbid: Vec<Matcher>, pub steps: Vec<PlannedStep> }
pub struct PlannedStep { pub edge: EdgeKey, pub actions: Vec<Action>, pub arrive: Identify, pub forbid: Vec<Matcher> }
pub struct ClassificationScope(BTreeSet<StateRef>);

pub struct Trace { pub version: u32, pub plan_digest: String, pub provenance: Provenance, pub paths: Vec<PathTrace> }
pub struct Provenance { pub app_sha: String, pub runner_sha: String, pub toolchain: Toolchain, pub profile: ProfileId }
pub struct PathTrace { pub id: String, pub entry: StateRef, pub launch: Arrival, pub steps: Vec<StepTrace> }
pub struct StepTrace { pub edge: EdgeKey, pub reach: Vec<Reach>, pub wait_trees: BTreeMap<String, String>, pub arrival: Arrival }
pub struct Arrival { pub outcome: StepOutcome, pub snapshot: Option<Snapshot>, pub forbidden_tree: Option<String> }
pub struct Snapshot { pub shot: String, pub tree: String, pub settled: bool }
pub struct Reach { pub action: usize, pub tactic: ReachTactic }
pub enum ReachTactic { Scroll, MenuPage, SwipeUp }
pub enum StepOutcome { Arrived, TimedOut, ActionFailed { action: usize, message: String }, NotRun }
pub struct Tree { pub root: Element, pub probes: Vec<ProbeResult> }
pub struct Element { pub role: Role, pub id: Option<String>, pub label: String, pub value: Option<String>, pub enabled: bool, pub selected: bool, pub frame: Rect, pub children: Vec<Element> }
pub struct ProbeResult { pub matcher: Matcher, pub matched: u32, pub hittable: u32 }

pub enum Classification { Known(StateRef), Unknown(Fingerprint), Ambiguous(Vec<StateRef>) }   // PR 3
```

The page embeds one entry per `Review`, ordered by profile id. Each entry carries its own graph, base and head run data, and cached captions. Screenshot URLs point into one shared `shots/` directory keyed by PNG digest. `to_review` names states and transitions by index, `repeats` maps a screen to the one that already shows all its changes, and `areas` holds the changed regions by check index.

```json
{
  "profiles": [
    {
      "id": "iphone-ax3-ja", "language": "ja", "region": "JP",
      "text_size": "AX3", "appearance": "light",
      "map": {}, "contexts": [], "states": [], "edges": [],
      "to_review": ["s0", "e3"], "repeats": {"e3": "s0"}, "areas": {},
      "base": {}, "head": {}, "captions": {}
    }
  ]
}
```
