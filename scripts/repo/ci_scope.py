"""Decide whether a pull request's changed paths can affect the app.

Reads one path per line on standard input and prints `app=true` or `app=false`
for `$GITHUB_OUTPUT`.
"""

import sys

APP_INDEPENDENT_TREES = ("tools/flowreview/", "VRT/Flows/", "experiments/video-flow/")
APP_INDEPENDENT_FILES = {
    ".github/workflows/flow-review.yml",
    ".github/workflows/video-flow-review.yml",
    "scripts/vrt/flowreview-capture.sh",
    "scripts/vrt/tests/test_flowreview_capture.py",
}
# Not every Markdown file: app targets bundle Markdown under App/, and fixtures cite their README.
DOCUMENTATION_TREE = "docs/"


def app_independent(path: str) -> bool:
    if path in APP_INDEPENDENT_FILES or path.startswith(APP_INDEPENDENT_TREES):
        return True
    return path.endswith(".md") and ("/" not in path or path.startswith(DOCUMENTATION_TREE))


def affects_app(paths: list[str]) -> bool:
    return not paths or not all(app_independent(path) for path in paths)


def main() -> None:
    paths = [line.strip() for line in sys.stdin if line.strip()]
    print(f"app={'true' if affects_app(paths) else 'false'}")


if __name__ == "__main__":
    main()
