# flowreview

flowreview declares an app's screen-transition graph in YAML, measures it on two revisions with a generic XCUITest runner, and writes an HTML review of the difference.

- [Design](docs/design.md) explains the model, the formats, and the decisions.
- [Flow format](docs/flow-format.md) lists the YAML keys, the checks, and the plan JSON.
- [Delivery plan](docs/plan.md) lists the pull requests that build the tool and their evidence.

## Build

Run these commands from this directory:

```sh
cargo build --release
cargo test
```

This directory is an independent Cargo workspace. It has its own `Cargo.lock`, and it moves out of the host repository without edits.

## Review a change locally in suwop

Run these commands from the suwop checkout that holds the change, with the Xcode of `VRT/environment.json` selected. Each capture builds one checkout and walks every context of `VRT/Flows` on the VRT simulator. The base capture runs head's flows and UI tests.

```sh
git worktree add --detach ../suwop-base origin/main
make flowreview-capture PROFILE=iphone-ax3-ja OUT=/tmp/flowreview/head
make flowreview-capture CHECKOUT=../suwop-base PROFILE=iphone-ax3-ja OUT=/tmp/flowreview/base
cargo run --locked --quiet --manifest-path tools/flowreview/Cargo.toml -- \
  review VRT/Flows --base /tmp/flowreview/base --head /tmp/flowreview/head \
  --base-flows ../suwop-base/VRT/Flows --out /tmp/flowreview/review
open /tmp/flowreview/review/index.html
```

- `CONTEXT=<id>` captures one context.
- Omit `--base-flows` when the base has no `VRT/Flows`. Review then reports no removed states.
- `flowreview verify VRT/Flows --trace /tmp/flowreview/head` checks that every arrival of one capture reached its state and met its expectations.
- `flowreview caption VRT/Flows --base … --head … --cache <dir>` asks a local ACP agent to describe each screen whose pair of arrivals changed. Pass the same directory to `review` as `--captions <dir>`.

On a same-repository pull request that changes the app, the UI tests, the flows, or this tool, the Flow review workflow runs the same captures, uploads the review and both traces as the `flow-review-<profile>` artifact, and fails when an arrival of head fails `flowreview verify`. A fork's pull request runs nothing.
