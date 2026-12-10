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
