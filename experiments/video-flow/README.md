# Video cancellation review pilot

Open the **video-flow-review** artifact from the optional “Video cancellation review (pilot)” PR workflow, unzip it, and open `video-flow.html` in a browser. The initial view shows the measured UI. Select a screen or arrow to inspect the observations. Portrait mode keeps graph labels at least 14 CSS px and supports scrolling and full-resolution pictures. The separate synthetic demo contains invented changes. No approved design mock is available.

To opt in, open a same-repository PR from a branch named `codex/video-flow-review-<topic>`. Opening, reopening or pushing to that PR remeasures its actual revisions, including application-only changes. Other branches and fork PRs skip both jobs. It runs independently from the normal CI matrices. The two clean runners check out the PR **base** and **head** application SHAs. Both instrument only XCTest using the identical head harness, then exercise the generated gallery video through PIN verification, cancellation and counter checks. The application sources are unmodified. The comparison footer records the base reference, PR head, each tested application SHA and the harness SHA. Both captures must match the declared Xcode, runtime build, device model, locale, text size, fixed clock and plan. A missing base artifact is shown as unmeasured; a missing head cannot produce a measured review.

State IDs pair screens. The ordered source/destination IDs pair actions. Image changes indicate differing PNG bytes and can include transient rendering. The assertions cover the fixture journal writes, server mutation attempts and VIDEO kind. Production data and real-device behavior are outside this scenario.

## Local replay

Use the repository's pinned developer tools. The driver compiles the supported English Gherkin scenario, requires an exact match with the saved operation list, and emits the typed Swift driver from that list. Dry-run and focused checks:

```sh
uv run --no-project python experiments/video-flow/compile.py
uv run --no-project python -m unittest discover -s experiments/video-flow
```

Run from the harness checkout on an Apple Silicon Mac with the iOS 26.4 runtime installed. Supply immutable base and PR head SHAs. Each subject path must be a separate, disposable clean Git worktree. The script creates a new Simulator, applies the same XCTest-only overlay in each subject, and removes that overlay on exit.

```sh
export BASE_SHA="YOUR_BASE_SHA" PR_HEAD_SHA="YOUR_HEAD_SHA"
git worktree add --detach ../flow-base "$BASE_SHA"
git worktree add --detach ../flow-head "$PR_HEAD_SHA"
EXPECTED_SHA="$BASE_SHA" bash experiments/video-flow/capture.sh ../flow-base ../evidence-base
EXPECTED_SHA="$PR_HEAD_SHA" bash experiments/video-flow/capture.sh ../flow-head ../evidence-head
uv run --no-project python experiments/video-flow/compare.py --base ../evidence-base --head ../evidence-head --out ../video-flow.html
```

Omit `--base` for a head-only review. Captures are retained as separate workflow artifacts for seven days. The HTML embeds the screenshots and needs no network access.
