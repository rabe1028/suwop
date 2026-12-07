#!/usr/bin/env bash
set -euo pipefail
SOURCE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# Git hooks export repository-local paths. The temporary repository must be isolated.
while IFS= read -r variable; do
  unset "$variable"
done < <(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
TEMP="$(mktemp -d)"
TEMP="$(cd "$TEMP" && pwd -P)"
trap 'rm -rf "$TEMP"' EXIT
git init --quiet --initial-branch=main "$TEMP/repo"
cd "$TEMP/repo"
REPO="$(git rev-parse --show-toplevel)"
mkdir -p .githooks .git/hooks
touch "$TEMP/shared-hook"
for hook in pre-commit pre-push; do
  cat > ".githooks/$hook" <<'HOOK'
#!/bin/sh
printf '%s\n' "$0" "$@"
HOOK
  chmod +x ".githooks/$hook"
done
git add .githooks
git -c user.name=Suwop -c user.email=test@example.invalid commit --quiet -m 'Hook fixtures'
ln -s "$TEMP/shared-hook" .git/hooks/pre-commit
if bash "$SOURCE/scripts/repo/install-hooks.sh" >/dev/null 2>&1; then
  echo "Setup replaced a shared hook." >&2
  exit 1
fi
[[ "$(readlink .git/hooks/pre-commit)" == "$TEMP/shared-hook" ]]
[[ ! -e .git/hooks/pre-push && ! -L .git/hooks/pre-push ]]
rm .git/hooks/pre-commit
ln -s "$TEMP/missing-hook" .git/hooks/pre-push
if bash "$SOURCE/scripts/repo/install-hooks.sh" >/dev/null 2>&1; then
  echo "Setup replaced a broken symlink." >&2
  exit 1
fi
[[ "$(readlink .git/hooks/pre-push)" == "$TEMP/missing-hook" ]]
[[ ! -e .git/hooks/pre-commit && ! -L .git/hooks/pre-commit ]]
rm .git/hooks/pre-push
printf 'original hook\n' > .git/hooks/pre-commit
if bash "$SOURCE/scripts/repo/install-hooks.sh" >/dev/null 2>&1; then
  echo "Setup replaced a regular hook." >&2
  exit 1
fi
[[ "$(cat .git/hooks/pre-commit)" == "original hook" ]]
rm .git/hooks/pre-commit
mkdir -p "$TEMP/custom-hooks"
printf 'user hook\n' > "$TEMP/custom-hooks/pre-commit"
git config --local core.hooksPath "$TEMP/custom-hooks"
if bash "$SOURCE/scripts/repo/install-hooks.sh" >/dev/null 2>&1; then
  echo "Setup ignored a custom hooksPath." >&2
  exit 1
fi
[[ "$(cat "$TEMP/custom-hooks/pre-commit")" == "user hook" ]]
[[ ! -e .git/hooks/pre-commit && ! -L .git/hooks/pre-commit ]]
git config --local --unset core.hooksPath
for hook in pre-commit pre-push; do
  ln -s "$REPO/.githooks/$hook" ".git/hooks/$hook"
done
bash "$SOURCE/scripts/repo/install-hooks.sh"
LINKED="$TEMP/linked worktree"
git worktree add --quiet --detach "$LINKED"

assert_hooks_run() {
  local worktree=$1 hook actual
  for hook in pre-commit pre-push; do
    actual="$(git -C "$worktree" hook run --ignore-missing "$hook" -- 'hook argument' 2>&1)"
    if [[ "$actual" != "$(printf '%s\n' "$worktree/.githooks/$hook" 'hook argument')" ]]; then
      echo "$hook did not run the target in $worktree: $actual" >&2
      exit 1
    fi
  done
}

assert_missing_hook_fails() {
  local worktree=$1 hook=$2 target output
  target="$worktree/.githooks/$hook"
  mv "$target" "$TEMP/removed-hook"
  if output="$(git -C "$worktree" hook run --ignore-missing "$hook" 2>&1)"; then
    echo "$hook silently succeeded with a missing target." >&2
    exit 1
  fi
  mv "$TEMP/removed-hook" "$target"
  if [[ "$output" != *"Suwop hook missing or not executable: $target"* ]]; then
    echo "$hook did not diagnose the missing target: $output" >&2
    exit 1
  fi
}

assert_hooks_run "$LINKED"
assert_missing_hook_fails "$LINKED" pre-commit
bash "$SOURCE/scripts/repo/install-hooks.sh"
for hook in pre-commit pre-push; do
  [[ -x ".git/hooks/$hook" && ! -L ".git/hooks/$hook" ]]
  cat > "$TEMP/custom-hooks/$hook" <<HOOK
#!/bin/sh
repo_hook="\$(git rev-parse --git-dir)/hooks/$hook"
if [ -x "\$repo_hook" ]; then exec "\$repo_hook" "\$@"; fi
HOOK
  chmod +x "$TEMP/custom-hooks/$hook"
done
git config --local core.hooksPath "$TEMP/custom-hooks"
LATER="$TEMP/later worktree"
git worktree add --quiet --detach "$LATER"
linked_hooks="$(git -C "$LINKED" rev-parse --absolute-git-dir)/hooks"
later_hooks="$(git -C "$LATER" rev-parse --absolute-git-dir)/hooks"
mkdir -p "$linked_hooks" "$later_hooks"
ln -s "$LINKED/.githooks/pre-push" "$linked_hooks/pre-push"
ln -s "$TEMP/unrelated/.githooks/pre-push" "$later_hooks/pre-push"
setup_from_linked() (
  cd "$LINKED"
  bash "$SOURCE/scripts/repo/install-hooks.sh"
)
if setup_from_linked >/dev/null 2>&1; then
  echo 'Setup replaced a foreign linked-worktree hook.' >&2
  exit 1
fi
[[ "$(readlink "$later_hooks/pre-push")" == "$TEMP/unrelated/.githooks/pre-push" ]]
[[ -L "$linked_hooks/pre-push" ]]
rm "$later_hooks/pre-push"
setup_from_linked
[[ -x "$linked_hooks/pre-push" && ! -L "$linked_hooks/pre-push" ]]
assert_hooks_run "$REPO"
assert_hooks_run "$LINKED"
assert_hooks_run "$LATER"
git worktree remove "$LINKED"
assert_hooks_run "$LATER"
assert_missing_hook_fails "$LATER" pre-push

# Exercise the real repository hooks with Git's inherited hook environment.
# A real foreign object must remain accessible from make, as SwiftPM's Git
# subprocesses need to inspect their own repositories rather than this one.
git init --quiet --initial-branch=main "$TEMP/foreign"
FOREIGN_BLOB="$(printf 'foreign dependency object\n' | git -C "$TEMP/foreign" hash-object -w --stdin)"
mkdir -p "$REPO/subdirectory" "$TEMP/alternate-objects"
printf 'ordinary index\n' > indexed.txt
git add indexed.txt
cp .git/index "$TEMP/alternate-index"
printf 'alternate staged index\n' > indexed.txt
GIT_INDEX_FILE="$TEMP/alternate-index" git add indexed.txt
cp .git/index "$TEMP/ordinary-index-before"
cp "$TEMP/alternate-index" "$TEMP/alternate-index-before"
cat > "$TEMP/global-config" <<'CONFIG'
[suwopHook]
    marker = global-configuration-preserved
CONFIG
cat > "$TEMP/assert-hook-environment.sh" <<'ASSERTIONS'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$(pwd -P)" != "$HOOK_EXPECT_ROOT" ]]; then
  printf 'Wrong make root: expected %s, observed %s\n' "$HOOK_EXPECT_ROOT" "$(pwd -P)" >&2
  exit 1
fi
if ! git -C "$HOOK_FOREIGN_REPO" cat-file -e "$HOOK_FOREIGN_BLOB"; then
  echo 'Foreign Git object unavailable under inherited repository environment.' >&2
  exit 1
fi
[[ "$(git -C "$HOOK_FOREIGN_REPO" cat-file -p "$HOOK_FOREIGN_BLOB")" == 'foreign dependency object' ]]
while IFS= read -r variable; do
  if declare -p "$variable" >/dev/null 2>&1; then
    echo "Repository-local environment leaked into make: $variable" >&2
    exit 1
  fi
done < <(git rev-parse --local-env-vars)
[[ "$(git -C "$HOOK_FOREIGN_REPO" config --get suwopHook.marker)" == 'global-configuration-preserved' ]]
if git -C "$HOOK_FOREIGN_REPO" config --get suwopHook.local; then
  echo 'Repository-local command configuration leaked into the dependency.' >&2
  exit 1
fi
[[ "$GIT_SSH_COMMAND" == 'ssh -o ServerAliveInterval=30' ]]
[[ "$HOOK_USER_SETTING" == 'user-environment-preserved' ]]
printf '%s\n' "$1" >> "$HOOK_CALL_LOG"
if [[ "${HOOK_FAIL_TARGET:-}" == "$1" ]]; then exit 23; fi
ASSERTIONS
cat > Makefile <<'MAKEFILE'
.PHONY: lint test
lint test:
	@bash "$(HOOK_ASSERTIONS)" "$@"
MAKEFILE

run_inherited_hook() {
  local hook=$1
  (
    cd "$REPO/subdirectory"
    env GIT_DIR="$REPO/.git" GIT_WORK_TREE="$REPO" \
      GIT_COMMON_DIR="$REPO/.git" GIT_OBJECT_DIRECTORY="$REPO/.git/objects" \
      GIT_ALTERNATE_OBJECT_DIRECTORIES="$TEMP/alternate-objects" \
      GIT_INDEX_FILE="$TEMP/alternate-index" GIT_PREFIX='subdirectory/' \
      GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=suwopHook.local \
      GIT_CONFIG_VALUE_0=repository-local-must-not-leak \
      GIT_CONFIG_GLOBAL="$TEMP/global-config" GIT_CONFIG_NOSYSTEM=1 \
      GIT_SSH_COMMAND='ssh -o ServerAliveInterval=30' \
      HOOK_USER_SETTING='user-environment-preserved' \
      HOOK_EXPECT_ROOT="$(cd "$REPO" && pwd -P)" HOOK_FOREIGN_REPO="$TEMP/foreign" \
      HOOK_FOREIGN_BLOB="$FOREIGN_BLOB" \
      HOOK_ASSERTIONS="$TEMP/assert-hook-environment.sh" \
      HOOK_CALL_LOG="$TEMP/hook-calls" \
      bash "$SOURCE/.githooks/$hook"
  )
}

run_inherited_hook pre-commit
run_inherited_hook pre-push
printf 'lint\ntest\n' > "$TEMP/expected-calls"
cmp "$TEMP/expected-calls" "$TEMP/hook-calls"
# Clearing GIT_INDEX_FILE for nested repositories must not modify either index.
cmp "$TEMP/ordinary-index-before" .git/index
cmp "$TEMP/alternate-index-before" "$TEMP/alternate-index"
# Neither hook may hide a failing normal make target.
for entry in 'pre-commit lint' 'pre-push test'; do
  read -r hook target <<< "$entry"
  if HOOK_FAIL_TARGET="$target" run_inherited_hook "$hook"; then
    echo "$hook ignored a failed make $target." >&2
    exit 1
  fi
done
printf 'Repository hooks isolate nested Git and preserve make checks.\n'
