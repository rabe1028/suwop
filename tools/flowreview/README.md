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

Run these Bash commands from the suwop checkout that holds the change, with the Xcode of `VRT/environment.json` selected. For each profile, capture head and then base on the same VRT simulator. The base capture runs head's flows and UI tests.

```bash
(
  set -e
  git worktree add --detach ../suwop-base origin/main
  out=$(mktemp -d)
  flowreview() { cargo run --locked --quiet --manifest-path tools/flowreview/Cargo.toml -- "$@"; }
  profiles=$(flowreview profiles VRT/Flows)
  traces=()
  while IFS= read -r profile; do
    make flowreview-capture PROFILE="$profile" OUT="$out/head/$profile"
    make flowreview-capture CHECKOUT=../suwop-base PROFILE="$profile" OUT="$out/base/$profile"
    traces+=(--base "$out/base/$profile" --head "$out/head/$profile")
  done <<< "$profiles"
  base_flows=()
  if [[ -d ../suwop-base/VRT/Flows ]] && flowreview check ../suwop-base/VRT/Flows; then
    base_flows=(--base-flows ../suwop-base/VRT/Flows)
  fi
  flowreview review VRT/Flows "${traces[@]}" "${base_flows[@]}" --out "$out/review"
  open "$out/review/index.html"
  failed=0
  while IFS= read -r profile; do
    flowreview verify VRT/Flows --trace "$out/head/$profile" || failed=1
  done <<< "$profiles"
  exit "$failed"
)
```

- For one revision, `make flowreview-capture OUT=<dir>` captures all profiles into `<dir>/<profile>`. Set `PROFILE=<id>` to capture just one into `OUT`.
- `CONTEXT=<id>` captures one context.
- Set `SUWOP_SIMULATOR_PRODUCTS=DerivedData/SimulatorProducts/current` after `make simulator-products` to capture head without rebuilding. Keep trace output outside the checkout or under an ignored directory so it doesn't change the product identity between profiles. Base captures still build from source with head's UI tests and runner.
- In the review page, choose a profile in the header to compare the same screen or transition at another text size, or with the app launched in another language and region.
- `--pages <dir>` also writes one self-contained `<profile>.html` page per profile. CI publishes those pages to GitHub Pull Request Artifacts so reviewers open the comparison inside the pull request. Viewers must enable Feature preview > Pull Request Artifacts. The full-resolution `flow-review` Actions artifact stays.
- `flowreview caption VRT/Flows --base … --head … --cache <dir>` accepts the same repeated trace arguments as review and asks a local ACP agent to describe screens whose pairs changed. Pass the cache directory to `review` as `--captions <dir>`.

Ordinary app PRs verify one Japanese standard-size plan. Add `[ci-full]` to the PR body before the next push to run every profile, or `[flow-compare]` on a same-repository app PR to request the full suite and a `flow-review` comparison artifact. See [Apple CI selection](../../docs/ci-efficiency.md#choosing-the-apple-checks).
