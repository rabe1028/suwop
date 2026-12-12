# Flow format reference

This page lists the keys of flow files, the rules that `flowreview check` enforces, and the plan JSON that `flowreview plan` writes. [design.md](design.md) explains why the format looks this way.

## Flow directory

A flow directory holds `profiles.yaml` and one context file per context. flowreview reads every file in the directory whose name ends in `.yaml`. It does not read subdirectories.

```
VRT/Flows/
	profiles.yaml
	library.yaml
	immich-pin.yaml
```

flowreview reads YAML 1.2. A plain scalar such as `9:41`, `no`, or `135790` stays a string wherever the format expects a string. An unknown key or a repeated key is an error.

## Identifiers

| Identifier | Characters |
| --- | --- |
| Context id | Lowercase letters, digits, and `-` |
| Profile id | Lowercase letters, digits, and `-` |
| State id | Letters, digits, `_`, and `-` |
| State reference | `state` for a state of the same context, or `context/state` |

## `profiles.yaml`

| Key | Type | Required | Meaning |
| --- | --- | --- | --- |
| `toolchain` | String | Yes | Path of the toolchain file, relative to the flow directory |
| `profiles` | Map of profile id to profile | Yes | At least one profile |

A profile has these keys:

| Key | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `platform` | `ios` or `macos` | Yes | | Platform trait |
| `language` | String | Yes | | Preferred language the capture launches the app with, matched by `only` and `except`. The simulator's system UI keeps its own language. |
| `app_language` | String | No | `language` | Language of the app's labels, compared with a context's `language`. Does not enter the plan JSON. |
| `region` | String | Yes | | Region trait |
| `text_size` | `XS`, `S`, `M`, `L`, `XL`, `XXL`, `XXXL`, `AX1`, `AX2`, `AX3`, `AX4`, or `AX5` | Yes | | Text size trait |
| `appearance` | `light` or `dark` | No | `light` | Appearance trait |
| `status_bar_time` | String | No | | Time that the capture shows in the status bar |
| `launch` | List of strings | No | `[]` | Launch arguments that follow each entry's arguments |
| `mask` | List of `{x, y, width, height}` | No | `[]` | Screenshot rectangles in pixels, from the top left, that the runner paints gray before it compares or saves a screenshot. Each value is a non-negative integer. The runner fails, and writes no trace, when a rectangle extends past the screenshot. |
| `tolerance` | Integer from 0 to 255 | No | `0` | Largest allowed difference in any pixel channel for review to count two compatible 8-bit PNGs as the same. With 0, review requires equal PNG digests. Does not affect capture or the plan digest. |

## Toolchain file

The toolchain file is JSON. It has the string keys `xcode`, `runtime`, and `device`. flowreview ignores its other keys.

## Context file

| Key | Type | Required | Meaning |
| --- | --- | --- | --- |
| `context` | Context id | Yes | Unique across the flow directory |
| `title` | String | Yes | Display name |
| `language` | String | When a matcher in the file has `label` | Language of the labels in this file |
| `isolated` | Boolean | No | Defaults to `false`. With `true`, arrivals expected in this context use [launch-set classification](#trace-json). |
| `entries` | Map of state id to entry | Yes | At least one entry |
| `states` | Map of state id to state | Yes | |
| `transitions` | List of transitions | No | |

### Entry

The key of an entry is a state of the same context. An entry has exactly one of these keys:

| Key | Type | Meaning |
| --- | --- | --- |
| `launch` | List of strings | Launch the app with these arguments. The state is the first screen. |
| `via` | State reference | Reach that state of another context, then take a transition from it to this entry's state. |

Each context's launch set contains the ordered argument lists of its own `launch` entries. For each `via` entry it also includes every list in the referenced state's context, including lists inherited through further `via` entries. The union is computed to a fixed point across all entries, before applying profile conditions or appending profile launch arguments.

### State

| Key | Type | Required | Meaning |
| --- | --- | --- | --- |
| `title` | String | Yes | Display name |
| `identify` | Identify | Yes | Says that a screen is this state |
| `expect` | List of matchers | No | Says what the screen must show |
| `forbid` | List of matchers | No | Says what must be absent from the first tree that satisfies `identify`, every accessibility settle sample, the snapshot tree, and any tree the snapshot's probes read |
| `only` | Condition | No | See [Conditions](#conditions) |
| `except` | Condition | No | See [Conditions](#conditions) |

Use `identify.none` to wait for a control to disappear, such as a dismissed sheet's Close button. Use `forbid` when finding the element on any sampled tree after arrival starts is a failure, such as a private filename that is still present when the unlock button appears. The runner starts checking `forbid` as soon as `identify` holds and continues capturing even when it finds a match. Like `expect`, `forbid` affects the verdict and leaves classification to `identify`. It defaults to `[]` and accepts tree matchers without `hittable`.

### Identify

| Key | Type | Meaning |
| --- | --- | --- |
| `all` | List of matchers | Every matcher matches an element. |
| `any` | List of matchers | When the list is not empty, at least one matcher matches an element. |
| `none` | List of matchers | No matcher matches an element. |

Each list defaults to `[]`. The three lists together hold at least one matcher.

### Matcher

A string `X` means `{id: X}`. A map has these keys:

| Key | Type | Meaning |
| --- | --- | --- |
| `id` | String matcher | Accessibility identifier |
| `role` | Role | Element type |
| `label` | String matcher | Accessibility label |
| `value` | String matcher | Accessibility value |
| `enabled` | Boolean | Element is enabled |
| `hittable` | Boolean | Element receives a tap at its center |
| `selected` | Boolean | Element is selected |

A bare string matches exactly. A string matcher can also be a map with exactly one key, `contains` for a substring or `prefix` for the start of the string. The text must be nonempty in all forms. Comparisons are case-sensitive and literal.

For example, `{label: {contains: 保存}}` matches a label of `変更を保存しました`, and `{id: {prefix: appleVisibilityInspect-}, selected: true}` matches any selected element whose identifier starts with `appleVisibilityInspect-`.

A matcher has at least one of `id`, `role`, and `label`. Either map form of `id` or `label` satisfies that rule. Review pairs elements using the identifiers recorded in their trees.

A role is the name of an `XCUIElement.ElementType` case except `any`: `other`, `application`, `group`, `window`, `sheet`, `drawer`, `alert`, `dialog`, `button`, `radioButton`, `radioGroup`, `checkBox`, `disclosureTriangle`, `popUpButton`, `comboBox`, `menuButton`, `toolbarButton`, `popover`, `keyboard`, `key`, `navigationBar`, `tabBar`, `tabGroup`, `toolbar`, `statusBar`, `table`, `tableRow`, `tableColumn`, `outline`, `outlineRow`, `browser`, `collectionView`, `slider`, `pageIndicator`, `progressIndicator`, `activityIndicator`, `segmentedControl`, `picker`, `pickerWheel`, `switch`, `toggle`, `link`, `image`, `icon`, `searchField`, `scrollView`, `scrollBar`, `staticText`, `textField`, `secureTextField`, `datePicker`, `textView`, `menu`, `menuItem`, `menuBar`, `menuBarItem`, `map`, `webView`, `incrementArrow`, `decrementArrow`, `timeline`, `ratingIndicator`, `valueIndicator`, `splitGroup`, `splitter`, `relevanceIndicator`, `colorWell`, `helpTag`, `matte`, `dockItem`, `ruler`, `rulerMarker`, `grid`, `levelIndicator`, `cell`, `layoutArea`, `layoutItem`, `handle`, `stepper`, `tab`, `touchBar`, and `statusItem`.

### Transition

| Key | Type | Required | Meaning |
| --- | --- | --- | --- |
| `from` | State reference | Yes | A state of this context |
| `to` | State reference | Yes | A state of any context |
| `name` | String | Yes | Name of the transition |
| `do` | List of actions | Yes | Actions in order. The list may be empty. |
| `only` | Condition | No | See [Conditions](#conditions) |
| `except` | Condition | No | See [Conditions](#conditions) |

The key of a transition is `(from, name, to)`. Two transitions of a context have different keys.

### Action

An action is a map with exactly one of the keys `tap`, `type`, `swipe`, `back`, and `wait`. `X` is a matcher.

| Form | Keys | Meaning |
| --- | --- | --- |
| `{tap: X}` | | Tap the element that matches `X`. |
| `{type: X, text: T}` | `text` is required. `secure` defaults to `false`. | Focus `X` and type `T`. `secure: true` marks `T` as a secret. |
| `{swipe: D}` | `on` is optional. | Swipe `up`, `down`, `left`, or `right` on the window, or on the element that matches `on`. |
| `{back: true}` | `back` takes only `true`. | Leave the screen with the navigation back button or a sheet dismissal. |
| `{wait: X}` | `present` defaults to `true`. `forbid` and `expect` default to `[]`. | Wait for an existing element that matches all of `X`, or for no element to match when `present` is `false`. On the first matching sample, every `expect` matcher must match and every `forbid` matcher must be absent. |

Action targets satisfy every field of their matcher, including an explicit `hittable` value where allowed.

`text` and `secure` belong only to `type`. `on` belongs only to `swipe`. `present`, `forbid`, and `expect` belong only to `wait`. When either check list is nonempty, the target and both lists use tree matchers without `hittable`. Only the wait target determines when the sample is taken. If a snapshot fails, the runner retries until the wait times out or a snapshot satisfies the target and `present` value.

Use wait checks for assertions at a specific point in a transition, such as checking for an enabled Share button and the absence of a stale raster the moment the photo preview appears.

```yaml
do:
  - {tap: source-apple}
  - wait: photoPreview
    forbid: [immichRaster]
    expect: [{id: Share, enabled: true}]
  - {wait: closeViewer}
```

To wait for a hittable control and then check the tree, put an unchecked wait with `hittable` first, then add a checked wait with a tree matcher for the control.

```yaml
do:
  - {wait: {id: Share, hittable: true}}
  - {wait: {id: Share, enabled: true}, forbid: [immichRaster]}
```

Use a state's `forbid` for absence from the start of arrival through snapshot capture. Use `identify.none` when disappearance is part of reaching the state. Use the state's `expect` for elements that must be in the captured arrival snapshot.

`secure` changes no behavior today. flowreview never copies an action's `text` into the review page or the caption prompt. What the field actually shows is captured in the screenshot and accessibility tree, and reaches both outputs through screenshots and tree changes. iOS shows the contents of a secure text field as dots. A normal text field can expose the typed value even if its flow action has `secure: true`. The plan carries `T` to the runner, and XCTest's own log records it. The capture's log directory and the CI artifact that keeps it on failure therefore contain `T`. Use only fixture secrets in flow files.

### Conditions

`only` and `except` are maps from a trait to a value. The traits are `platform`, `language`, `region`, `text_size`, and `appearance`. Each value equals the value of that trait in at least one profile.

- A state or transition with `only` is kept for a profile that has every listed value.
- A state or transition with `except` is left out for a profile that has every listed value.
- A transition is left out when its `from` or `to` state is left out.
- An entry is left out when its state is left out.

## `flowreview check`

`flowreview check <flows>` reads the flow directory, validates it, and plans every context on every profile.

It reports these errors:

- A YAML or JSON syntax error, an unknown key, a repeated key, a missing key, or a value of the wrong type
- An identifier that breaks [Identifiers](#identifiers)
- A context id that two files declare
- A `from`, `to`, `via`, or entry key that names no state, or a context that no file declares
- A `from` that names a state of another context
- Two transitions with the same key
- A context without entries, or an entry without exactly one of `launch` and `via`
- A transition from another context into an isolated context when the source's launch set contains a list absent from the target's launch set. The check covers all declared transitions, including transitions that every profile drops and sources without isolation. The error gives a missing launch list at the transition's position.
- An `identify` without matchers, or a matcher without `id`, `role`, and `label`
- A state's `forbid` matcher or a checked wait's target, `forbid`, or `expect` matcher with `hittable`
- A `label` in a file without `language`
- An `only` or `except` value that no profile has
- An action that breaks [Action](#action)
- A missing toolchain file, or a toolchain file without `xcode`, `runtime`, or `device`
- A `profiles.yaml` without profiles
- Each plan error of [Plan errors](#plan-errors)

Each error is one line on standard error: `<file>:<line>:<column>: <message>`, or `<file>: <message>` when there is no position. Lines are sorted by file and position. The last line counts the errors.

On success, the command writes a summary line and one coverage line per context and profile to standard output:

```
VRT/Flows: 2 contexts, 6 states, 8 transitions, 0 conditional parts, 3 profiles
immich-pin on iphone-ax3-ja: 2 paths cover 4 of 4 transitions
immich-pin on iphone-default-en: 2 paths cover 4 of 4 transitions
immich-pin on iphone-default-ja: 2 paths cover 4 of 4 transitions
library on iphone-ax3-ja: 2 paths cover 4 of 4 transitions
library on iphone-default-en: 2 paths cover 4 of 4 transitions
library on iphone-default-ja: 2 paths cover 4 of 4 transitions
```

A conditional part is a state or transition with `only` or `except`.

| Exit code | Meaning |
| --- | --- |
| 0 | No errors |
| 1 | At least one error |
| 2 | Wrong arguments |

## `flowreview profiles`

`flowreview profiles <flows>` loads and validates the flow files without planning any paths. It prints one profile id per line, in id order, and uses the exit codes of `flowreview check`.

## `flowreview plan`

`flowreview plan <flows> [--context <id>] --profile <id>` writes one plan as JSON to standard output. It exits with the codes of `flowreview check`.

### Paths

The plan covers every transition that the profile keeps in every context, or in the one context that `--context` names, including transitions whose `to` is in another context.

- For each transition, flowreview takes the shortest path from an entry of the transition's context to its `from` state, then the transition. A path inside the context uses only transitions whose `from` and `to` are both in the context.
- A `launch` entry starts a path with no steps. A `via` entry starts with the shortest path to the `via` state in that state's context, followed by a transition from the `via` state to the entry's state.
- flowreview drops a path that is a prefix of another path, also when the longer path belongs to another context.
- Paths are ordered by their first different transition. Transitions are ordered by context id, then by their order in the file.
- Path ids are `p01`, `p02`, and so on, in that order. They change when the plan changes.

### Plan errors

- No entry reaches the `from` state of a transition. flowreview omits this error when an entry of the context already failed.
- `via` entries form a cycle.
- No entry reaches the state that a `via` entry names.
- No transition leads from a `via` state to its entry's state.
- A context on a path declares a `language` that differs from the profile's `app_language`.

### Plan JSON

```json
{
	"version": 1,
	"contexts": ["immich-pin"],
	"profile": {"id": "iphone-ax3-ja", "platform": "ios", "language": "ja", "region": "JP", "text_size": "AX3", "appearance": "light", "status_bar_time": "9:41", "launch": ["--large-text"], "mask": [{"x": 380, "y": 2576, "width": 446, "height": 30}]},
	"toolchain": {"xcode": "27.2", "runtime": "com.apple.CoreSimulator.SimRuntime.iOS-27-2", "device": "com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro"},
	"probes": [],
	"paths": [{
		"id": "p02",
		"entry": "library/gallery",
		"launch": ["--immich-visibility-fixture", "--selected-video-source", "--large-text"],
		"arrive": {"all": [{"id": "galleryOptions"}, {"id": "photo-33333333-3333-4333-8333-333333333333"}], "any": [], "none": [{"role": "button", "label": "写真を閉じる"}]},
		"steps": [{
			"edge": {"from": "immich-pin/credentials", "name": "Cancel sign-in", "to": "library/viewer"},
			"actions": [{"kind": "tap", "target": {"id": "closeImmichLocked"}}],
			"arrive": {"all": [{"role": "button", "label": "写真を編集"}, {"role": "button", "label": "写真を閉じる"}], "any": [], "none": [{"id": "lockDisplayedImmichPhoto"}, {"id": "closeImmichLocked"}]}
		}]
	}]
}
```

The example shows one step of one path.

| Field | Type | Meaning |
| --- | --- | --- |
| `version` | Number | Plan format version, `1` |
| `contexts` | List of strings | Ids of the contexts whose transitions the plan covers, in id order. Without `--context`, every context. |
| `profile` | Object | The profile, with the keys of `profiles.yaml` and `id`, but without `app_language` and `tolerance`. `status_bar_time` is absent when the profile has none. |
| `toolchain` | Object | `xcode`, `runtime`, and `device` from the toolchain file |
| `probes` | List of matchers | Every distinct matcher that sets `hittable`, from the `identify` and `expect` of every state that the profile keeps, in every context |
| `paths` | List of paths | |

A path:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | String | Path id |
| `entry` | String | `context/state` of the launch entry where the path starts |
| `launch` | List of strings | The entry's `launch` arguments, then the profile's `launch` arguments |
| `arrive` | Identify | The `identify` of the entry state |
| `forbid` | List of matchers | The `forbid` of the entry state, omitted when empty |
| `steps` | List of steps | |

A step:

| Field | Type | Meaning |
| --- | --- | --- |
| `edge` | Object | The transition key: `from`, `name`, and `to`, with `from` and `to` as `context/state` |
| `actions` | List of actions | The transition's actions |
| `arrive` | Identify | The `identify` of the `to` state |
| `forbid` | List of matchers | The `forbid` of the `to` state, omitted when empty |

An identify always has the arrays `all`, `any`, and `none`. A matcher has only the keys that the flow file sets. In arrivals, action targets, and probes, exact text stays a JSON string, `contains` and `prefix` are single-key JSON objects, and `selected` is a JSON boolean when present.

An action has a `kind` and the keys of its kind:

| `kind` | Keys |
| --- | --- |
| `tap` | `target` |
| `type` | `target`, `text`, `secure` |
| `swipe` | `direction`, and `on` when the flow file sets it |
| `back` | None |
| `wait` | `target`, `present`, and nonempty `forbid` and `expect` lists |

## Trace JSON

A version 1 trace records the launch arrival and each step's arrival. When an arrival has a snapshot, the snapshot contains the relative paths `shot` and `tree`. It may also contain a boolean `settled`, which defaults to `true` when absent. The runner writes `"settled": false` when no two consecutive screenshots match within 3 seconds and it saves the last screenshot instead.

An arrival can also name a relative `forbidden_tree` path, such as `trees/p01-0-forbidden.json`. It holds the first tree where a `forbid` matcher matched, with an empty `probes` list. Verify and review match the expected state's `forbid` against that tree and the snapshot tree. Either tree can fail the arrival, and a named forbidden tree without a matching element is a trace error. Existing version 1 traces can omit `forbidden_tree`.

A step's optional `wait_trees` object maps exactly the completed checked waits' zero-based action indices to `trees/<path id>-<step number>-wait<action index>.json`. The step number matches the arrival snapshot name. The runner saves the first matching tree as `root` for every completed checked wait, including passing checks. Verify and review confirm the wait and evaluate its checks on that root. An extra key, a missing or invalid tree, or a different filename is a trace error. A wait that times out still fails as an action failure.

Verify and review accept a trace only when its `plan_digest` is the SHA-256 of the bytes that `flowreview plan` writes for the current flows and the trace's profile, with or without one `--context`. The recorded paths must also match the plan's path IDs, entries, and transition keys in order. Capture again if the trace no longer matches.

Verify and review choose a scope for each arrival using its expected state. At launch the expected state is the path's entry. After a step it is the transition's target. A timed-out or failed arrival with a snapshot uses the same rule.

When the expected state's context is non-isolated, every state the profile keeps is eligible. When the context is isolated, every non-isolated context contributes the states the profile keeps, and an isolated context contributes those states only when its launch set contains the path's original entry argument list.

If zero states in the scope match, the result is an unknown screen with its fingerprint. If several states in the scope match, the result is ambiguous. Review applies the same scope to both traces of a pair, and the viewer data and caption selection use those classifications.

Review counts an arrival only when its snapshot classifies as the expected state. It reports `changed` for a tree difference, settled PNGs that differ by more than the profile's `tolerance`, or a position that only one side reached, and `inconclusive` when the trees match but either frame is unsettled. Matching trees and settled PNGs within the tolerance give `same`. Review reports `unreached_in_base`, `unreached_in_head`, or `unreached_in_both` when the respective sides reach the item at no position, and `removed` for a declaration found only in `--base-flows`.

## `flowreview verify`

`flowreview verify <flows> --trace <dir> [--settled]` reads `<dir>/trace.json` and the files it names, and checks every arrival against the flows on the trace's profile with the same check as the review. It writes one line per arrival to standard output, then a count:

```
ok p01 step 0: expected library/gallery, arrived, reached library/gallery, screenshot did not settle
FAIL p01 step 1: expected library/viewer, timed_out, reached library/menu
FAIL p01 step 2: expected library/menu, not_run, no snapshot
FAIL p02 step 0: expected library/gallery, arrived, reached library/gallery, unmet expectation {"id":"writeCount","value":"0"}
FAIL p02 step 1: expected library/viewer, action_failed [0]: …, reached an unknown screen [button:galleryOptions]
FAIL p02 step 2: expected library/menu, not_run, no snapshot
5 of 6 arrivals failed
```

Step 0 is the launch arrival. An arrival passes when its outcome is `arrived`, its snapshot tree classifies as the expected state, and all state and wait checks pass. Each wait check failure names the zero-based action index, matcher, and evidence file. The review viewer shows the same failure on the arrival row. `no snapshot` means the runner took no tree, because the step did not run or the app was not running.

When a snapshot has `"settled": false`, verify appends `, screenshot did not settle` without changing the verdict, unless `--settled` is given, which fails that arrival. The review page shows the same note with the arrival check.

| Exit code | Meaning |
| --- | --- |
| 0 | Every arrival passed |
| 1 | An arrival failed, the flows or a named file could not be read, or the trace was unsupported, had no paths, or did not match the current flows |
| 2 | Wrong arguments |

## `flowreview review` and `flowreview caption`

```text
flowreview review <flows> --base <trace>... --head <trace>... --out <dir> [--base-flows <dir>] [--captions <dir>]
flowreview caption <flows> --base <trace>... --head <trace>... --cache <dir> [--agent <command>] [--agent-meta <json>]
```

Repeat `--base <trace>` and `--head <trace>` for multiple profiles. Both commands pair the traces by the profile id in their provenance, regardless of argument order. Every profile must have exactly one base and one head trace with the same plan digest. All base traces must have the same `app_sha`, and so must all head traces. suwop's capture records a checkout with uncommitted changes to tracked files as `<commit>-dirty-<tree>`, where the tree id covers those changes, so two such builds share an `app_sha` only when their tracked files match. Untracked files, such as a capture's own output inside the checkout, are not part of it. Two traces of one side may not share an `app_sha` that is empty or ends in `-dirty`, because it names no content. A profile's base and head traces must also have the same `runner_sha`, the revision of the runner that captured them, and it may not be empty or end in `-dirty`. suwop's capture stamps `runner_sha` with the SHA-256 of the head checkout's runner inputs, its UI tests, flows, runner, tool, capture scripts, and pinned tool versions, uncommitted and untracked files included. A base captured earlier with the same inputs therefore pairs with a new head, and an edit to any of them between two captures makes them differ. Every profile must also be captured over the same contexts, all of them or the same one. The other options are single-use.

Review writes one page with the pairs in profile id order. Caption writes captions for changed screenshot pairs across all supplied profiles to one cache. Give that cache to review as `--captions` to display the captions.
